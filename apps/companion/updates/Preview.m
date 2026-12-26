#import <UIKit/UIKit.h>

extern void tornante_preview(void);

__attribute__((constructor))
static void observeForeground(void) {
    [NSNotificationCenter.defaultCenter
        addObserverForName:UIApplicationDidBecomeActiveNotification
        object:nil queue:NSOperationQueue.mainQueue
        usingBlock:^(NSNotification *note) { tornante_preview(); }];
}
