#import <AVFoundation/AVFoundation.h>
#import <AppKit/AppKit.h>
#import <ApplicationServices/ApplicationServices.h>
#import <Carbon/Carbon.h>
#import <ServiceManagement/ServiceManagement.h>
#include <assert.h>

// Изолированный NSTextView без окна. Системные запросы и отправку событий
// замещаем на границе AX: тест не читает активный редактор и не печатает в него.
static NSTextView *editor;
static id current;
static BOOL testTrusted, secure, focused, testSettable, protectedField, ignoreWrite;
static NSUInteger posted;
static NSString *bundle;
@interface LocalWorkspace : NSObject
@end
@implementation LocalWorkspace
+ (instancetype)sharedWorkspace { return current; }
- (NSRunningApplication *)frontmostApplication { return focused ? current : nil; }
- (NSString *)bundleIdentifier { return bundle; }
- (pid_t)processIdentifier { return getpid(); }
- (BOOL)isTerminated { return NO; }
- (BOOL)openURL:(NSURL *)url { (void)url; abort(); }
@end

static AXError readAttribute(AXUIElementRef target, CFStringRef attr, CFTypeRef *value) {
    assert(target);
    if (CFEqual(attr, kAXFocusedUIElementAttribute)) *value=CFRetain(target);
    else if (CFEqual(attr, kAXRoleAttribute)) *value=CFRetain(kAXTextAreaRole);
    else if (CFEqual(attr,kAXSubroleAttribute)&&protectedField) *value=CFRetain(kAXSecureTextFieldSubrole);
    else if (CFEqual(attr,kAXSelectedTextRangeAttribute)) {
        CFRange r=CFRangeMake(editor.selectedRange.location,editor.selectedRange.length);
        *value=AXValueCreate(kAXValueTypeCFRange,&r);
    } else return kAXErrorAttributeUnsupported;
    return kAXErrorSuccess;
}
static AXError setAttribute(AXUIElementRef target, CFStringRef attr, CFTypeRef value) {
    assert(target && testSettable && CFEqual(attr,kAXSelectedTextAttribute));
    if (!ignoreWrite) [editor insertText:(__bridge NSString *)value replacementRange:editor.selectedRange];
    return kAXErrorSuccess;
}
static void postLocal(pid_t pid, CGEventRef event) {
    assert(pid==getpid() && CGEventGetFlags(event)==0);
    if(CGEventGetType(event)!=kCGEventKeyDown)return;
    posted++;
    UniChar chars[20]; UniCharCount len=0;
    CGEventKeyboardGetUnicodeString(event,20,&len,chars);
    assert(len && !CFStringIsSurrogateHighCharacter(chars[len-1]));
    [editor insertText:[NSString stringWithCharacters:chars length:len] replacementRange:editor.selectedRange];
}
#define NSWorkspace LocalWorkspace
#define AXIsProcessTrusted() testTrusted
#define IsSecureEventInputEnabled() secure
#define CGPreflightPostEventAccess() true
#define AXUIElementCopyAttributeValue readAttribute
#define AXUIElementSetAttributeValue setAttribute
#define AXUIElementIsAttributeSettable(t,a,b) (*(b)=testSettable,kAXErrorSuccess)
#define AXUIElementSetMessagingTimeout(t,v) ((void)0)
#define CGEventPostToPid postLocal
#import "../src/platform.m"

static int32_t insert(NSString *s) {
    return molvi_insert((const uint8_t *)s.UTF8String,strlen(s.UTF8String));
}
int main(void){@autoreleasepool{
    [NSApplication sharedApplication];
    current=[LocalWorkspace new];
    editor=[[NSTextView alloc] initWithFrame:NSMakeRect(0,0,400,200)];
    editor.string=@"до после";
    [editor setSelectedRange:NSMakeRange(3,5)];
    focused=YES; testSettable=YES;
    assert(molvi_target()==InsertAccess);
    testTrusted=YES; protectedField=YES;assert(molvi_target()==InsertProtected);
    protectedField=NO;secure=YES;assert(molvi_target()==InsertProtected);
    secure=NO;assert(molvi_target()==InsertOK);
    focused=NO;assert(insert(@"не вставлять")==InsertChanged);
    focused=YES;assert(molvi_target()==InsertOK);
    [editor setSelectedRange:NSMakeRange(0,0)];assert(insert(@"не вставлять")==InsertChanged);
    assert([editor.string isEqualToString:@"до после"]);
    [editor setSelectedRange:NSMakeRange(3,5)];assert(molvi_target()==InsertOK);
    assert(insert(@"текст")==InsertOK);
    assert([editor.string isEqualToString:@"до текст"]);
    assert(insert(@"повтор")==InsertNoField);
    ignoreWrite=YES;assert(molvi_target()==InsertOK);assert(insert(@"не принято")==InsertCheck);assert(!molvi_confirm());
    assert(!posted);
    // Pi Roam: AX объявляет запись доступной и возвращает успех, но редактор
    // не видит изменения. Даже в этом случае посылаем текст ровно один раз.
    bundle=@"com.earendil.pi-roam";
    assert(molvi_target()==InsertOK);
    assert(insert(@" в Pi")==InsertCheck);assert(molvi_confirm());
    assert(posted==1 && [editor.string isEqualToString:@"до текст в Pi"]);
    assert(molvi_target()==InsertOK);focused=NO;
    assert(insert(@"лишнее")==InsertChanged && posted==1);
    focused=YES;bundle=nil;posted=0;
    testSettable=NO;assert(molvi_target()==InsertOK);
    NSString *sample=@"1234567890123456789🌍 — Проверка диктовки";
    assert(insert(sample)==InsertCheck); assert(molvi_confirm());assert(!molvi_confirm());
    assert(posted>=2 && [editor.string isEqualToString:[@"до текст в Pi" stringByAppendingString:sample]]);
    puts("NSTextView: AX, Unicode, selection, focus, secure input, permissions, verification and one-shot OK");
}}
