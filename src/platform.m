#import <AVFoundation/AVFoundation.h>
#import <AppKit/AppKit.h>
#import <ApplicationServices/ApplicationServices.h>
#import <Carbon/Carbon.h>
#import <ServiceManagement/ServiceManagement.h>
#include <stdbool.h>
#include <stdint.h>

typedef void (*MolviCallback)(int32_t);
enum { MolviToggle = 1, MolviSettings = 2, MolviMicResponse = 4, MolviCaptureDone = 5,
       MolviOutside = 6, MolviRefresh = 8, MolviEscape = 9 };
static MolviCallback callback;
static NSStatusItem *statusItem;
static NSTimer *accessTimer;
static NSImage *idleImage;
static NSPanel *capturePanel;
static bool prefsOpen, recording, wantsFocus, pendingFocus;
static id outsideGlobal, outsideLocal;
static void updateEscape(void);

static NSPanel *runePanel(void) {
    for (NSWindow *window in NSApp.windows) {
        if ([window isKindOfClass:NSClassFromString(@"RuneOverlayPanel")] && window.visible &&
            window.canBecomeKeyWindow && (window.styleMask & NSWindowStyleMaskNonactivatingPanel))
            return (NSPanel *)window;
    }
    return nil;
}

static void releasePanel(NSPanel *panel) {
    if (panel.keyWindow && panel.visible) {
        // orderFront без makeKey возвращает неактивирующую панель, но не фокус.
        [panel orderOut:nil];
        [panel orderFront:nil];
    }
}

static void focusIfVisible(void) {
    if (!pendingFocus || !prefsOpen || capturePanel) return;
    NSPanel *panel = runePanel();
    if (!panel) return; // Rune ещё может обрабатывать запрос show().
    pendingFocus = false;
    panel.becomesKeyOnlyIfNeeded = NO;
    [panel makeFirstResponder:panel.contentView];
    [panel makeKeyWindow];
}

// Только фокус окна. Поле внутри Rune выбирает сам интерфейс.
void molvi_search_focus(bool focus) {
    wantsFocus = pendingFocus = focus;
    if (focus) focusIfVisible();
    else if (!capturePanel) {
        NSPanel *panel = runePanel();
        panel.becomesKeyOnlyIfNeeded = YES;
        releasePanel(panel);
    }
}

static void checkOutsideClick(NSEvent *event) {
    if (!prefsOpen) return;
    NSWindow *icon = statusItem.button.window;
    NSPanel *panel = runePanel();
    NSWindow *window = event.window;
    if (window && (window == icon || window == panel)) return;
    // У глобального события нет локального окна. Проверяем координаты самого
    // нажатия, а не положение мыши к моменту доставки асинхронного события.
    NSPoint point = event.locationInWindow;
    if (window) point = [window convertPointToScreen:point];
    if ((icon && NSPointInRect(point, icon.frame)) || (panel && NSPointInRect(point, panel.frame))) return;
    pendingFocus = false;
    callback(MolviOutside);
}

static void watchOutside(bool prefs) {
    if (prefs == prefsOpen) return;
    prefsOpen = prefs;
    if (!prefs) {
        if (outsideGlobal) [NSEvent removeMonitor:outsideGlobal];
        if (outsideLocal) [NSEvent removeMonitor:outsideLocal];
        outsideGlobal = outsideLocal = nil;
        molvi_search_focus(false);
        return;
    }
    NSEventMask clicks = NSEventMaskLeftMouseDown | NSEventMaskRightMouseDown | NSEventMaskOtherMouseDown;
    outsideGlobal = [NSEvent addGlobalMonitorForEventsMatchingMask:clicks handler:^(NSEvent *event) {
        checkOutsideClick(event);
    }];
    outsideLocal = [NSEvent addLocalMonitorForEventsMatchingMask:clicks handler:^NSEvent *(NSEvent *event) {
        checkOutsideClick(event);
        return event;
    }];
    focusIfVisible();
}

// NSStatusBarButton не удерживает target. Delegate приложения принадлежит Rune.
@interface MolviActions : NSObject
@end
@implementation MolviActions
- (void)statusClick:(id)sender {
    (void)sender;
    callback(MolviSettings);
}
- (void)windowChanged:(NSNotification *)note {
    NSPanel *panel = note.object;
    if (![panel isKindOfClass:NSClassFromString(@"RuneOverlayPanel")]) return;
    // Не отводим ввод от редактора при кликах по обычным кнопкам Rune.
    panel.becomesKeyOnlyIfNeeded = !wantsFocus && !capturePanel;
    if (pendingFocus) focusIfVisible();
    updateEscape();
}
@end
static MolviActions *actions;

void molvi_init(MolviCallback handler) {
    callback = handler;
    if (statusItem) return;
    actions = [MolviActions new];
    runePanel().becomesKeyOnlyIfNeeded = YES;
    for (NSNotificationName name in @[NSWindowDidChangeOcclusionStateNotification,
                                      NSWindowDidBecomeKeyNotification, NSWindowDidResignKeyNotification])
        [NSNotificationCenter.defaultCenter addObserver:actions selector:@selector(windowChanged:) name:name object:nil];
    statusItem = [NSStatusBar.systemStatusBar statusItemWithLength:NSSquareStatusItemLength];
    statusItem.autosaveName = @"MolviStatus";
    statusItem.visible = YES;
    // Векторный шаблон окрашивается самой macOS под фон строки меню.
    NSURL *url = [NSBundle.mainBundle URLForResource:@"MolvoTemplate" withExtension:@"pdf"];
    if (url) {
        idleImage = [[NSImage alloc] initWithContentsOfURL:url];
        idleImage.size = NSMakeSize(18, 18);
        idleImage.template = YES;
    }
    statusItem.button.imagePosition = NSImageOnly;
    statusItem.button.identifier = @"io.kotuke.molvi.status";
    statusItem.button.target = actions;
    statusItem.button.action = @selector(statusClick:);
    [statusItem.button sendActionOn:NSEventMaskLeftMouseUp | NSEventMaskRightMouseUp];
}

// Положение значка и координаты Rune считаются от разных краёв экрана.
bool molvi_menu_anchor(double *out) {
    NSWindow *window = statusItem.button.window;
    NSScreen *screen = window.screen;
    if (!window || !screen || !NSIntersectsRect(screen.frame, window.frame)) return false;
    NSRect visible = screen.visibleFrame;
    out[0] = NSMidX(window.frame);
    out[1] = NSMaxY(NSScreen.screens.firstObject.frame) - NSMaxY(visible);
    out[2] = NSMinX(visible);
    out[3] = NSMaxX(visible);
    return true;
}

// Состояние кнопки и временных обработчиков приходит одним снимком из Rust.
void molvi_menu(const char *json) {
    if (!statusItem || !json) return;
    NSDictionary *state = [NSJSONSerialization JSONObjectWithData:[NSData dataWithBytes:json length:strlen(json)] options:0 error:NULL];
    if (![state isKindOfClass:NSDictionary.class]) return;
    BOOL live = [state[@"live"] boolValue], finishing = [state[@"finishing"] boolValue];
    NSString *label = live ? (finishing ? @"Молво — завершение диктовки" : @"Молво — идёт диктовка") : @"Молво — локальная диктовка";
    NSImage *img = live ? nil : idleImage;
    if (!img) {
        NSString *symbol = live ? @"stop.circle.fill" : @"waveform.circle.fill";
        img = [NSImage imageWithSystemSymbolName:symbol accessibilityDescription:label];
        NSImageSymbolConfiguration *cfg = [NSImageSymbolConfiguration configurationWithPointSize:16 weight:NSFontWeightMedium];
        img = [img imageWithSymbolConfiguration:cfg];
        img.template = YES;
    }
    statusItem.button.image = img;
    statusItem.button.imagePosition = img ? NSImageOnly : NSNoImage;
    statusItem.button.title = img ? @"" : @"М";
    NSString *key = state[@"key"];
    statusItem.button.toolTip = key.length && !finishing && ![state[@"result"] boolValue]
        ? [NSString stringWithFormat:@"%@ (%@)", label, key] : label;
    [statusItem.button setAccessibilityLabel:label];
    recording = live && !finishing;
    watchOutside([state[@"prefs"] boolValue]);
    updateEscape();
    [accessTimer invalidate]; accessTimer = nil;
    if ([state[@"watch"] boolValue]) {
        BOOL trusted = [state[@"trusted"] boolValue];
        accessTimer = [NSTimer scheduledTimerWithTimeInterval:1.0 repeats:YES block:^(NSTimer *timer) {
            if (trusted != AXIsProcessTrusted()) { [timer invalidate]; callback(MolviRefresh); }
        }];
    }
}

typedef struct {
    uint16_t code;
    uint32_t modifiers;
} Shortcut;

static UInt32 modifierForKey(uint16_t code) {
    switch (code) {
        case kVK_Command: case kVK_RightCommand: return cmdKey;
        case kVK_Shift: case kVK_RightShift: return shiftKey;
        case kVK_Option: case kVK_RightOption: return optionKey;
        case kVK_Control: case kVK_RightControl: return controlKey;
        case kVK_Function: return kEventKeyModifierFnMask;
        default: return 0;
    }
}

static UInt32 carbonModifiers(NSEventModifierFlags flags) {
    return ((flags & NSEventModifierFlagCommand) ? cmdKey : 0) |
           ((flags & NSEventModifierFlagShift) ? shiftKey : 0) |
           ((flags & NSEventModifierFlagOption) ? optionKey : 0) |
           ((flags & NSEventModifierFlagControl) ? controlKey : 0) |
           ((flags & NSEventModifierFlagFunction) ? kEventKeyModifierFnMask : 0);
}

// Ждём отпускания той же физической клавиши. Любое промежуточное
// изменение флагов исключает одиночное нажатие до отпускания всех клавиш.
typedef struct {
    UInt32 held;
    uint16_t candidate;
} ModifierState;

static bool releasedAlone(ModifierState *state, NSEvent *event) {
    UInt32 flags = carbonModifiers(event.modifierFlags);
    uint16_t code = event.keyCode;
    bool released = !flags && state->held && state->candidate == code && modifierForKey(code);
    state->candidate = !state->held && flags && flags == modifierForKey(code) ? code : UINT16_MAX;
    state->held = flags;
    return released;
}

static id captureMonitor, lostFocusObserver;
static ModifierState captureModifiers, modifierState;
static Shortcut selection;
static bool hasSelection;

static void finishCapture(bool selected, Shortcut key) {
    NSPanel *panel = capturePanel;
    capturePanel = nil;
    if (captureMonitor) [NSEvent removeMonitor:captureMonitor];
    if (lostFocusObserver) [NSNotificationCenter.defaultCenter removeObserver:lostFocusObserver];
    captureMonitor = lostFocusObserver = nil;
    hasSelection = selected;
    selection = key;
    if (!wantsFocus && panel.visible) {
        panel.becomesKeyOnlyIfNeeded = YES;
        releasePanel(panel);
    }
    updateEscape();
    if (callback) callback(MolviCaptureDone);
}

void molvi_cancel_capture(void) {
    if (capturePanel) finishCapture(false, (Shortcut){0});
}

bool molvi_captured(uint16_t *code, uint32_t *modifiers) {
    if (!hasSelection) return false;
    hasSelection = false;
    *code = selection.code;
    *modifiers = selection.modifiers;
    return true;
}

static NSEvent *captureEvent(NSEvent *event) {
    if (!capturePanel.keyWindow || (event.window && event.window != capturePanel)) return event;
    uint16_t code = event.keyCode;
    if (event.type == NSEventTypeFlagsChanged) {
        if ((code == kVK_CapsLock && !carbonModifiers(event.modifierFlags)) ||
            releasedAlone(&captureModifiers, event)) finishCapture(true, (Shortcut){code, 0});
    } else if (!event.isARepeat) {
        UInt32 modifiers = carbonModifiers(event.modifierFlags);
        // AppKit помечает стрелки и F-клавиши как Function даже без физического Fn.
        if (!(captureModifiers.held & kEventKeyModifierFnMask)) modifiers &= ~kEventKeyModifierFnMask;
        finishCapture(true, (Shortcut){code, modifiers});
    }
    return nil;
}

void molvi_capture(void) {
    if (capturePanel) return;
    hasSelection = false;
    modifierState = (ModifierState){0};
    capturePanel = runePanel();
    capturePanel.becomesKeyOnlyIfNeeded = NO;
    updateEscape();
    [capturePanel makeFirstResponder:capturePanel.contentView];
    [capturePanel makeKeyWindow];
    if (!capturePanel.keyWindow) {
        finishCapture(false, (Shortcut){0});
        return;
    }
    captureModifiers = (ModifierState){.held = carbonModifiers(NSEvent.modifierFlags), .candidate = UINT16_MAX};
    lostFocusObserver = [NSNotificationCenter.defaultCenter
        addObserverForName:NSWindowDidResignKeyNotification object:capturePanel queue:nil
        usingBlock:^(NSNotification *note) {
            if (note.object == capturePanel) molvi_cancel_capture();
        }];
    captureMonitor = [NSEvent addLocalMonitorForEventsMatchingMask:NSEventMaskKeyDown | NSEventMaskFlagsChanged
                                                         handler:^NSEvent *(NSEvent *event) {
        return captureEvent(event);
    }];
    if (!captureMonitor) molvi_cancel_capture();
}

static Shortcut binding;
static EventHotKeyRef hotkey, escapeKey;
static UInt32 hotkeyID, escapeID;
static const OSType signature = 'Mlvi', escapeSignature = 'Mesc';
static id globalFlags, localFlags;

// Проверяем только счётчики, не принимая событий текста или кликов других приложений.
static const CGEventType activityTypes[] = {
    kCGEventKeyDown, kCGEventKeyUp, kCGEventLeftMouseDown, kCGEventRightMouseDown,
    kCGEventOtherMouseDown, kCGEventScrollWheel,
};

static void modifierEvent(NSEvent *event) {
    if (!globalFlags || capturePanel || IsSecureEventInputEnabled() || NSEvent.pressedMouseButtons) {
        modifierState = (ModifierState){0};
        return;
    }
    static uint32_t counts[sizeof(activityTypes) / sizeof(activityTypes[0])];
    static NSTimeInterval pressedAt;
    if (binding.code == kVK_CapsLock) {
        // Слушаем изменение состояния Caps Lock, не отменяя действие macOS.
        if (event.keyCode == kVK_CapsLock && !carbonModifiers(event.modifierFlags)) callback(MolviToggle);
        return;
    }
    bool released = releasedAlone(&modifierState, event);
    if (event.keyCode != binding.code || (!released && modifierState.candidate != binding.code)) return;

    CGEventSourceStateID source = kCGEventSourceStateCombinedSessionState;
    if (!released) pressedAt = event.timestamp;
    NSTimeInterval elapsed = NSProcessInfo.processInfo.systemUptime - pressedAt;
    for (size_t i = 0; i < sizeof(activityTypes) / sizeof(activityTypes[0]); i++) {
        uint32_t count = CGEventSourceCounterForEventType(source, activityTypes[i]);
        if (!released) counts[i] = count;
        // Глобальный монитор асинхронный: другое событие могло прийти ещё до первого снимка.
        else if (count != counts[i] || CGEventSourceSecondsSinceLastEventType(source, activityTypes[i]) < elapsed)
            return;
    }
    if (released) callback(MolviToggle);
}

static void stopModifierMonitors(void) {
    if (globalFlags) [NSEvent removeMonitor:globalFlags];
    if (localFlags) [NSEvent removeMonitor:localFlags];
    globalFlags = localFlags = nil;
    modifierState = (ModifierState){0};
}

static bool bindModifier(Shortcut key) {
    if (key.modifiers || !AXIsProcessTrusted()) return false;
    if (!globalFlags) {
        globalFlags = [NSEvent addGlobalMonitorForEventsMatchingMask:NSEventMaskFlagsChanged
                                                            handler:^(NSEvent *event) {
            modifierEvent(event);
        }];
        // Глобальный монитор не получает события, адресованные самому Молво.
        localFlags = [NSEvent addLocalMonitorForEventsMatchingMask:NSEventMaskFlagsChanged
                                                          handler:^NSEvent *(NSEvent *event) {
            modifierEvent(event);
            return event;
        }];
        if (!globalFlags || !localFlags || (hotkey && UnregisterEventHotKey(hotkey) != noErr)) {
            stopModifierMonitors();
            return false;
        }
    }
    hotkey = NULL;
    modifierState = (ModifierState){0};
    binding = key;
    updateEscape();
    return true;
}

static bool needsEscape(void) {
    if ((!recording && !prefsOpen) || capturePanel ||
        (hotkey && binding.code == kVK_Escape && !binding.modifiers)) return false;
    NSPanel *panel = runePanel();
    return !panel.keyWindow && (recording || panel != nil);
}

static OSStatus hotkeyPressed(EventHandlerCallRef next, EventRef event, void *context) {
    (void)next;
    (void)context;
    EventHotKeyID key;
    if (GetEventParameter(event, kEventParamDirectObject, typeEventHotKeyID,
                          NULL, sizeof(key), NULL, &key) != noErr) return eventNotHandledErr;
    if (key.signature == escapeSignature) {
        if (escapeKey && key.id == escapeID && needsEscape()) callback(MolviEscape);
        return noErr;
    }
    if (!hotkey || key.signature != signature || key.id != hotkeyID) return eventNotHandledErr;
    // Повторный выбор действующей комбинации ничего не меняет и не запускает диктовку.
    if (capturePanel) molvi_cancel_capture();
    else callback(MolviToggle);
    return noErr;
}

static bool systemShortcut(Shortcut key) {
    CFArrayRef list = NULL;
    if (CopySymbolicHotKeys(&list) != noErr || !list) return false;
    NSArray *shortcuts = CFBridgingRelease(list);
    for (NSDictionary *item in shortcuts) {
        if ([item[(__bridge NSString *)kHISymbolicHotKeyEnabled] boolValue] &&
            [item[(__bridge NSString *)kHISymbolicHotKeyCode] unsignedIntValue] == key.code &&
            [item[(__bridge NSString *)kHISymbolicHotKeyModifiers] unsignedIntValue] == key.modifiers)
            return true;
    }
    return false;
}

static bool ensureHotkeyHandler(void) {
    static EventHandlerRef handler;
    if (!handler) {
        EventTypeSpec press = {kEventClassKeyboard, kEventHotKeyPressed};
        if (InstallApplicationEventHandler(hotkeyPressed, 1, &press, NULL, &handler) != noErr)
            return false;
    }
    return true;
}

static bool removeEscape(void) {
    if (escapeKey && UnregisterEventHotKey(escapeKey) != noErr) return false;
    escapeKey = NULL;
    return true;
}

// При фокусе Escape обрабатывает Rune, а при захвате это допустимая новая
// клавиша. В фоне резервируем только свободный Escape, без монитора ввода.
static void updateEscape(void) {
    if (!needsEscape()) {
        removeEscape();
        return;
    }
    if (escapeKey || IsSecureEventInputEnabled() || systemShortcut((Shortcut){kVK_Escape, 0}) ||
        !ensureHotkeyHandler()) return;
    EventHotKeyID identifier = {escapeSignature, escapeID + 1};
    EventHotKeyRef ref;
    if (RegisterEventHotKey(kVK_Escape, 0, identifier, GetApplicationEventTarget(),
                            kEventHotKeyExclusive, &ref) == noErr) {
        escapeKey = ref;
        escapeID = identifier.id;
    }
}

bool molvi_set_hotkey(uint16_t code, uint32_t modifiers) {
    if (!callback || code > 0x7f ||
        (modifiers & ~(cmdKey | shiftKey | optionKey | controlKey | kEventKeyModifierFnMask))) return false;
    Shortcut key = {code, modifiers};
    if (modifierForKey(code) || code == kVK_CapsLock) return bindModifier(key);
    if (hotkey && binding.code == code && binding.modifiers == modifiers) return true;
    if (systemShortcut(key)) return false;

    if (!ensureHotkeyHandler()) return false;
    if (code == kVK_Escape && !modifiers && !removeEscape()) return false;
    // При конфликте оставляем работавшее сочетание зарегистрированным.
    EventHotKeyID identifier = {signature, hotkeyID + 1};
    EventHotKeyRef replacement;
    if (RegisterEventHotKey(code, modifiers, identifier, GetApplicationEventTarget(),
                            kEventHotKeyExclusive, &replacement) != noErr) {
        updateEscape();
        return false;
    }
    if (hotkey && UnregisterEventHotKey(hotkey) != noErr) {
        UnregisterEventHotKey(replacement);
        updateEscape();
        return false;
    }
    stopModifierMonitors();
    hotkey = replacement;
    hotkeyID = identifier.id;
    binding = key;
    updateEscape();
    return true;
}

bool molvi_autostart(void) {
    return SMAppService.mainAppService.status == SMAppServiceStatusEnabled;
}

bool molvi_set_autostart(bool on) {
    SMAppService *service = SMAppService.mainAppService;
    SMAppServiceStatus status = service.status;
    if (on) {
        if (status == SMAppServiceStatusEnabled) return true;
        return [service registerAndReturnError:NULL] && service.status == SMAppServiceStatusEnabled;
    }
    return status == SMAppServiceStatusNotRegistered || [service unregisterAndReturnError:NULL];
}

bool molvi_trusted(void) {
    return AXIsProcessTrusted();
}

void molvi_request_access(void) {
    NSDictionary *options = @{(__bridge NSString *)kAXTrustedCheckOptionPrompt: @YES};
    if (!AXIsProcessTrustedWithOptions((__bridge CFDictionaryRef)options)) {
        NSURL *url = [NSURL URLWithString:@"x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility"];
        [NSWorkspace.sharedWorkspace openURL:url];
    }
}

static NSRunningApplication *targetApp;
static id targetField;

static id focusedField(NSRunningApplication *app) {
    if (!app || app.terminated || [app isEqual:NSRunningApplication.currentApplication] ||
        ![app isEqual:NSWorkspace.sharedWorkspace.frontmostApplication] ||
        !molvi_trusted() || IsSecureEventInputEnabled()) return nil;

    // У самого приложения спрашиваем редактор, а не временный объект системного меню.
    AXUIElementRef application = AXUIElementCreateApplication(app.processIdentifier);
    if (!application) return nil;
    AXUIElementSetMessagingTimeout(application, 0.35f);
    CFTypeRef field = NULL;
    AXError error = AXUIElementCopyAttributeValue(application, kAXFocusedUIElementAttribute, &field);
    CFRelease(application);
    if (!field && (error == kAXErrorAttributeUnsupported || error == kAXErrorNoValue)) {
        AXUIElementRef system = AXUIElementCreateSystemWide();
        if (!system) return nil;
        error = AXUIElementCopyAttributeValue(system, kAXFocusedUIElementAttribute, &field);
        CFRelease(system);
    }
    id result = CFBridgingRelease(field);
    pid_t pid;
    if (error != kAXErrorSuccess || !field || CFGetTypeID(field) != AXUIElementGetTypeID() ||
        AXUIElementGetPid(field, &pid) != kAXErrorSuccess || pid != app.processIdentifier) return nil;
    return result;
}

// Подроль и признак защищённого содержимого необязательны. Ошибка связи — не отсутствие признака.
static bool isUnprotected(AXUIElementRef field, CFStringRef attribute, CFTypeRef forbidden) {
    CFTypeRef value = NULL;
    AXError error = AXUIElementCopyAttributeValue(field, attribute, &value);
    if (error == kAXErrorAttributeUnsupported || error == kAXErrorNoValue) return true;
    if (error != kAXErrorSuccess || !value) return false;
    bool allowed = CFGetTypeID(value) == CFGetTypeID(forbidden) && !CFEqual(value, forbidden);
    CFRelease(value);
    return allowed;
}

// Коды совпадают с Insert в platform.rs. Не читаем содержимое редактора или буфер.
enum { InsertOK, InsertAccess, InsertNoField, InsertProtected, InsertChanged,
       InsertUnsupported, InsertCheck, InsertUnconfirmed };
static int32_t inspectField(AXUIElementRef field) {
    if (!field) return InsertNoField;
    AXUIElementSetMessagingTimeout(field, 0.35f);
    if (!isUnprotected(field, kAXSubroleAttribute, kAXSecureTextFieldSubrole) ||
        !isUnprotected(field, (__bridge CFStringRef)NSAccessibilityContainsProtectedContentAttribute, kCFBooleanTrue))
        return InsertProtected;
    CFTypeRef role = NULL;
    if (AXUIElementCopyAttributeValue(field, kAXRoleAttribute, &role) != kAXErrorSuccess || !role)
        return InsertNoField;
    bool input = CFEqual(role, kAXTextFieldRole) || CFEqual(role, kAXTextAreaRole) || CFEqual(role, kAXComboBoxRole);
    CFRelease(role);
    return input ? InsertOK : InsertUnsupported;
}

static CFRange selectionRange(AXUIElementRef field) {
    CFTypeRef value = NULL;
    CFRange range = CFRangeMake(kCFNotFound, 0);
    if (AXUIElementCopyAttributeValue(field, kAXSelectedTextRangeAttribute, &value) == kAXErrorSuccess && value) {
        if (CFGetTypeID(value) == AXValueGetTypeID() && AXValueGetType(value) == kAXValueTypeCFRange)
            AXValueGetValue(value, kAXValueTypeCFRange, &range);
        CFRelease(value);
    }
    return range;
}

static int32_t targetStatus;
static CFRange originalRange;
static CFIndex expectedCaret;
void molvi_forget(void) {
    targetApp = nil;
    targetField = nil;
    targetStatus = InsertNoField;
    originalRange = CFRangeMake(kCFNotFound, 0);
    expectedCaret = kCFNotFound;
}

int32_t molvi_target(void) {
    molvi_forget();
    if (!molvi_trusted()) return targetStatus = InsertAccess;
    if (IsSecureEventInputEnabled()) return targetStatus = InsertProtected;
    // Неактивирующая NSPanel может всё же стать key при клике по кнопке.
    NSWindow *key = NSApp.keyWindow;
    if (key.styleMask & NSWindowStyleMaskNonactivatingPanel) [key resignKeyWindow];
    NSRunningApplication *app = NSWorkspace.sharedWorkspace.frontmostApplication;
    id field = focusedField(app);
    targetStatus = inspectField((__bridge AXUIElementRef)field);
    if (targetStatus == InsertOK) {
        targetApp = app;
        targetField = field;
        originalRange = selectionRange((__bridge AXUIElementRef)field);
    }
    return targetStatus;
}

static bool stillFocused(void) {
    id current = focusedField(targetApp);
    return current && targetField && CFEqual((__bridge CFTypeRef)targetField, (__bridge CFTypeRef)current);
}

// Некоторые редакторы дают AX только на чтение. Посылаем Unicode непосредственно
// исходному процессу, без Cmd+V, смены фокуса, раскладки и перезаписи буфера.
static bool sendUnicode(NSString *text, pid_t pid) {
    for (NSUInteger start = 0; start < text.length;) {
        NSUInteger count = MIN(20u, text.length - start);
        if (start + count < text.length && CFStringIsSurrogateHighCharacter([text characterAtIndex:start + count - 1])) count--;
        UniChar chars[20];
        [text getCharacters:chars range:NSMakeRange(start, count)];
        CGEventRef down = CGEventCreateKeyboardEvent(NULL, 0, true);
        CGEventRef up = CGEventCreateKeyboardEvent(NULL, 0, false);
        bool ok = down && up && stillFocused() && inspectField((__bridge AXUIElementRef)targetField) == InsertOK;
        if (ok) {
            CGEventSetFlags(down, 0); CGEventSetFlags(up, 0);
            CGEventKeyboardSetUnicodeString(down, count, chars);
            CGEventKeyboardSetUnicodeString(up, count, chars);
            CGEventPostToPid(pid, down); CGEventPostToPid(pid, up);
        }
        if (down) CFRelease(down);
        if (up) CFRelease(up);
        if (!ok) return false;
        start += count;
    }
    return true;
}

static int32_t writeTarget(NSString *text) {
    if (targetStatus != InsertOK) return targetStatus;
    if (!molvi_trusted()) return InsertAccess;
    if (IsSecureEventInputEnabled()) return InsertProtected;
    if (!text.length || !stillFocused()) return InsertChanged;
    AXUIElementRef field = (__bridge AXUIElementRef)targetField;
    int32_t status = inspectField(field);
    if (status != InsertOK) return status;
    CFRange before = selectionRange(field);
    if (originalRange.location != kCFNotFound &&
        (originalRange.location != before.location || originalRange.length != before.length)) return InsertChanged;
    // В редакторе Pi Roam (WKWebView) запись AXSelectedText сообщает успех,
    // но не порождает input. Выбираем способ до первой записи: повтор после
    // сомнительного ответа мог бы продублировать уже вставленную фразу.
    if (![targetApp.bundleIdentifier isEqualToString:@"com.earendil.pi-roam"]) {
        Boolean settable = false;
        AXError capability = AXUIElementIsAttributeSettable(field, kAXSelectedTextAttribute, &settable);
        if (!stillFocused()) return InsertChanged;
        if (capability == kAXErrorSuccess && settable) {
            AXError result = AXUIElementSetAttributeValue(field, kAXSelectedTextAttribute, (__bridge CFStringRef)text);
            if (result == kAXErrorSuccess) {
                if (before.location < 0) return InsertOK;
                expectedCaret = before.location + (CFIndex)text.length;
                CFRange after = selectionRange(field);
                return after.location == expectedCaret && after.length == 0 ? InsertOK : InsertCheck;
            }
            // После тайм-аута неизвестно, применил ли редактор изменение. Не дублируем его.
            if (result != kAXErrorAttributeUnsupported && result != kAXErrorNotImplemented) return InsertUnconfirmed;
        } else if (capability != kAXErrorSuccess && capability != kAXErrorAttributeUnsupported &&
                   capability != kAXErrorNotImplemented) return InsertUnsupported;
    }
    if (before.location < 0 || before.length < 0 || !CGPreflightPostEventAccess() ||
        !isUnprotected(field, CFSTR("AXEditable"), kCFBooleanFalse)) return InsertUnsupported;
    expectedCaret = before.location + (CFIndex)text.length;
    return sendUnicode(text, targetApp.processIdentifier) ? InsertCheck : InsertUnconfirmed;
}

int32_t molvi_insert(const uint8_t *bytes, size_t length) {
    NSString *text = [[NSString alloc] initWithBytes:bytes length:length encoding:NSUTF8StringEncoding];
    int32_t status = writeTarget(text);
    if (status != InsertCheck) molvi_forget();
    else targetStatus = InsertUnconfirmed;
    return status;
}

bool molvi_confirm(void) {
    bool ok = false;
    if (expectedCaret >= 0 && stillFocused()) {
        CFRange after = selectionRange((__bridge AXUIElementRef)targetField);
        ok = after.location == expectedCaret && !after.length;
    }
    molvi_forget();
    return ok;
}

bool molvi_copy(const uint8_t *bytes, size_t length) {
    NSString *text = [[NSString alloc] initWithBytes:bytes length:length encoding:NSUTF8StringEncoding];
    if (!text.length) return false;
    NSPasteboard *board = NSPasteboard.generalPasteboard;
    [board clearContents];
    return [board setString:text forType:NSPasteboardTypeString];
}

int32_t molvi_mic_permission(void) {
    switch ([AVCaptureDevice authorizationStatusForMediaType:AVMediaTypeAudio]) {
        case AVAuthorizationStatusNotDetermined: return 0;
        case AVAuthorizationStatusAuthorized: return 2;
        default: return 1;
    }
}

void molvi_request_mic(void) {
    [AVCaptureDevice requestAccessForMediaType:AVMediaTypeAudio completionHandler:^(BOOL granted) {
        (void)granted;
        dispatch_async(dispatch_get_main_queue(), ^{
            if (callback) callback(MolviMicResponse);
        });
    }];
}

void molvi_open_mic_settings(void) {
    NSURL *url = [NSURL URLWithString:@"x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone"];
    [NSWorkspace.sharedWorkspace openURL:url];
}

void molvi_system_language(char *buffer, size_t capacity) {
    NSString *preferred = NSLocale.preferredLanguages.firstObject;
    NSString *code = preferred ? [NSLocale localeWithLocaleIdentifier:preferred].languageCode : nil;
    if (![code getCString:buffer maxLength:capacity encoding:NSUTF8StringEncoding]) buffer[0] = '\0';
}
