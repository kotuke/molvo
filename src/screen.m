#import <AppKit/AppKit.h>

// Rune оперирует пунктами от верхнего левого угла основного экрана. Берём
// глобальную позицию, иначе движение самого окна искажает смещение захвата.
void molvi_pointer(double *out) {
    NSEvent *event = NSApp.currentEvent;
    NSPoint p = NSEvent.mouseLocation;
    if (event.window && (event.type == NSEventTypeLeftMouseDown ||
        event.type == NSEventTypeLeftMouseDragged || event.type == NSEventTypeLeftMouseUp)) {
        p = [event.window convertPointToScreen:event.locationInWindow];
    }
    NSScreen *primary = NSScreen.screens.firstObject;
    NSScreen *screen = primary;
    for (NSScreen *candidate in NSScreen.screens) {
        if (NSPointInRect(p, candidate.frame)) { screen = candidate; break; }
    }
    CGFloat top = NSMaxY(primary.frame);
    NSRect visible = screen.visibleFrame;
    out[0] = p.x; out[1] = top - p.y;
    out[2] = NSMinX(visible); out[3] = top - NSMaxY(visible);
    out[4] = NSWidth(visible); out[5] = NSHeight(visible);
    out[6] = NSMidX(screen.frame);
    out[7] = NSMinX(visible) - NSMinX(screen.frame) > 8 ? -1 :
             NSMaxX(screen.frame) - NSMaxX(visible) > 8 ? 1 : 0;
}
