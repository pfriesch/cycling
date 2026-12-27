#import <UIKit/UIKit.h>

// A Bluetooth restoration can launch the process without creating a scene.
// Exact's Swift providers are created on demand by the first scene.
extern void tornante_launch(void);

@interface TornanteLaunch : NSObject
@end

@implementation TornanteLaunch
+ (void)load {
    [NSNotificationCenter.defaultCenter addObserver:self selector:@selector(launch:)
        name:UIApplicationDidFinishLaunchingNotification object:nil];
}
+ (void)launch:(NSNotification *)notification {
    tornante_launch();
}
@end
