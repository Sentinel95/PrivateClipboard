#import <Foundation/Foundation.h>

// Only canonical versions reach the URL constructor. Never follow a URL supplied by metadata.
static BOOL pcValidVersion(id value) {
    if (![value isKindOfClass:[NSString class]] || [value length] > 29)
        return NO;
    NSArray *pieces = [value componentsSeparatedByString:@"."];
    if (pieces.count != 3)
        return NO;
    for (NSString *part in pieces) {
        if (!part.length || part.length > 9 || (part.length > 1 && [part hasPrefix:@"0"]))
            return NO;
        for (NSUInteger i = 0; i < part.length; ++i) {
            unichar c = [part characterAtIndex:i];
            if (c < '0' || c > '9')
                return NO;
        }
    }
    return YES;
}

static NSString *pcMacVersion(NSData *data) {
    if (!data.length || data.length > 4096)
        return nil;
    id record = [NSJSONSerialization JSONObjectWithData:data options:0 error:NULL];
    if (![record isKindOfClass:[NSDictionary class]])
        return nil;
    NSString *v = [record objectForKey:@"version"];
    if (!pcValidVersion(v))
        return nil;
    NSString *name = [NSString stringWithFormat:@"PrivateClipboard-%@-macOS-universal.dmg", v];
    return [name isEqual:[record objectForKey:@"file"]] ? v : nil;
}

static BOOL pcNewer(NSString *version, NSString *installed) {
    if (!pcValidVersion(version) || !pcValidVersion(installed))
        return NO;
    NSArray *a = [version componentsSeparatedByString:@"."];
    NSArray *b = [installed componentsSeparatedByString:@"."];
    for (NSUInteger i = 0; i < 3; ++i) {
        NSInteger x = [[a objectAtIndex:i] integerValue];
        NSInteger y = [[b objectAtIndex:i] integerValue];
        if (x != y)
            return x > y;
    }
    return NO;
}

static BOOL pcDue(BOOL enabled, double last, double now) {
    return enabled && (last <= 0 || now < last || now - last >= 86400);
}

// A status button can take focus before the click action reaches the controller.
static BOOL pcShouldHide(BOOL visible, BOOL statusClick, NSInteger eventNumber, NSInteger dismissed) {
    return visible || (statusClick && eventNumber > 0 && eventNumber == dismissed);
}
