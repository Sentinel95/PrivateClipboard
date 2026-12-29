#import "../src/Updates.h"
#import "../src/PanelState.h"
#include <assert.h>
#include <stdio.h>

static NSString *check(NSString *json) {
    return pcMacVersion([json dataUsingEncoding:NSUTF8StringEncoding]);
}
int main(void) {
    @autoreleasepool {
        assert([check(@"{\"version\":\"0.9.9\",\"file\":\"PrivateClipboard-0.9.9-macOS-universal.dmg\"}") isEqual:@"0.9.9"]);
        assert(!check(@"{\"version\":\"1.0.0\",\"file\":\"PrivateClipboard-1.0.0-x64.msi\"}"));
        assert(!check(@"{\"version\":\"1.0.0\",\"file\":\"PrivateClipboard-1.0.1-macOS-universal.dmg\"}"));
        assert(!check(@"[]") && !check(@"{\"version\":false}") && !check(@"offline"));
        assert(!pcMacVersion([NSMutableData dataWithLength:4097]));
        assert(!pcValidVersion(@"01.1.0") && !pcValidVersion(@"1.0.0-rc") && !pcValidVersion(@"1.1"));
        assert(!pcValidVersion(@"1.2.3/../x") && !pcValidVersion(@"1.0.0000000000"));
        assert(pcNewer(@"0.10.0",@"0.9.9") && pcNewer(@"1.0.0",@"0.99.99"));
        assert(pcNewer(@"0.9.10",@"0.9.9") && !pcNewer(@"0.9.9",@"0.9.9"));
        assert(!pcNewer(@"0.9.5",@"0.9.9") && !pcNewer(nil,@"0.9.9"));
        assert(!pcDue(NO,0,100) && pcDue(YES,0,100));
        assert(pcDue(YES,100,86500) && !pcDue(YES,100,86499) && pcDue(YES,200,100));
        BOOL open = NO;
        for (int i = 0; i < 10000; ++i) {
            assert(pcChangePanel(&open, PCToggle, NO) == PCOpenPanel && open);
            assert(pcChangePanel(&open, PCShow, NO) == PCNoChange && open);
            assert(pcChangePanel(&open, PCOutside, YES) == PCNoChange && open);
            assert(pcChangePanel(&open, PCToggle, NO) == PCClosePanel && !open);
            assert(pcChangePanel(&open, PCOutside, NO) == PCNoChange && !open);
        }
        assert(pcChangePanel(&open, PCShow, NO) == PCOpenPanel);
        assert(pcChangePanel(&open, PCOutside, NO) == PCClosePanel && !open);
        assert(pcChangePanel(&open, PCHide, NO) == PCNoChange);
        assert(pcChangePanel(&open, PCToggle, YES) == PCNoChange && !open);
        puts("PASS 10000 panel cycles, repeated show, outside dismissal and modal guards");
        puts("PASS Mac release metadata, version order, offline defaults, daily interval");
    }
    return 0;
}
