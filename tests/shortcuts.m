#import "../src/platform.m"
#include <assert.h>
@interface TestPanel: NSObject @end
@implementation TestPanel
- (BOOL)isKeyWindow { return YES; }
- (BOOL)isVisible { return NO; }
@end
static void key(NSEventType type, uint16_t code, NSEventModifierFlags flags){
  if(!capturePanel) capturePanel=(NSPanel *)(id)[TestPanel new];
  NSEvent *e=[NSEvent keyEventWithType:type location:NSZeroPoint modifierFlags:flags timestamp:1 windowNumber:0 context:nil characters:@"" charactersIgnoringModifiers:@"" isARepeat:NO keyCode:code];
  assert(captureEvent(e)==nil);
}
static void check(uint16_t expected, UInt32 mask){
  uint16_t k; UInt32 m;assert(molvi_captured(&k,&m));assert(k==expected && m==mask);assert(!molvi_captured(&k,&m));captureModifiers=(ModifierState){0};
}
int main(void){@autoreleasepool{
  key(NSEventTypeKeyDown,kVK_ANSI_A,0);check(kVK_ANSI_A,0);
  key(NSEventTypeKeyDown,kVK_Escape,0);check(kVK_Escape,0);
  key(NSEventTypeKeyDown,kVK_F6,NSEventModifierFlagFunction);check(kVK_F6,0);
  key(NSEventTypeFlagsChanged,kVK_CapsLock,NSEventModifierFlagCapsLock);check(kVK_CapsLock,0);
  key(NSEventTypeFlagsChanged,kVK_RightOption,NSEventModifierFlagOption);assert(!hasSelection);
  key(NSEventTypeFlagsChanged,kVK_RightOption,0);check(kVK_RightOption,0);
  key(NSEventTypeFlagsChanged,kVK_Shift,NSEventModifierFlagShift);
  key(NSEventTypeKeyDown,kVK_ANSI_D,NSEventModifierFlagShift|NSEventModifierFlagCommand);check(kVK_ANSI_D,cmdKey|shiftKey);
  key(NSEventTypeFlagsChanged,kVK_Function,NSEventModifierFlagFunction);assert(!hasSelection);
  key(NSEventTypeFlagsChanged,kVK_Function,0);check(kVK_Function,0);
  puts("7 shortcut cases OK");
}}
