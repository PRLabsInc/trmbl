#import <AppKit/AppKit.h>

typedef void (*oh_bar_callback)(int action);

static const CGFloat WIDE = 264, ROW = 21, HEAD = 25, EDGE = 12;

static NSColor *shade(int hex) {
    return [NSColor colorWithSRGBRed:(hex >> 16 & 255) / 255.0 green:(hex >> 8 & 255) / 255.0 blue:(hex & 255) / 255.0 alpha:1];
}

static oh_bar_callback chosen;
static const CGFloat FOOT = 24;

static void oh_bar_close(void);

@interface OHPanel : NSView
@property(nonatomic) NSInteger hover;
@property(nonatomic, copy) NSDictionary *state;
@property(nonatomic, strong) NSMutableDictionary<NSString *, NSImage *> *pictures;
@end

@implementation OHPanel
- (BOOL)isFlipped {
    return YES;
}

- (NSArray *)rows {
    NSArray *rows = self.state[@"rows"];
    return [rows isKindOfClass:NSArray.class] ? rows : @[];
}

- (CGFloat)tall {
    CGFloat y = 74;
    for (NSDictionary *r in self.rows) y += [r[@"head"] boolValue] ? HEAD : ROW;
    return y + 4;
}

- (CGFloat)whole {
    return self.tall + 6 + 2 * FOOT + 4;
}

- (NSInteger)footAt:(NSPoint)at {
    CGFloat top = self.tall + 6;
    if (at.y < top || at.x < 0 || at.x > WIDE) return -1;
    NSInteger i = (NSInteger)((at.y - top) / FOOT);
    return i < 2 ? i : -1;
}

- (void)updateTrackingAreas {
    [super updateTrackingAreas];
    for (NSTrackingArea *a in self.trackingAreas.copy) [self removeTrackingArea:a];
    [self addTrackingArea:[[NSTrackingArea alloc] initWithRect:NSZeroRect options:NSTrackingMouseMoved | NSTrackingMouseEnteredAndExited | NSTrackingActiveAlways | NSTrackingInVisibleRect owner:self userInfo:nil]];
}

- (void)point:(NSEvent *)event {
    NSInteger now = event ? [self footAt:[self convertPoint:event.locationInWindow fromView:nil]] : -1;
    if (now == self.hover) return;
    self.hover = now;
    self.needsDisplay = YES;
}

- (void)mouseMoved:(NSEvent *)event {
    [self point:event];
}

- (void)mouseExited:(NSEvent *)event {
    [self point:nil];
}

- (void)mouseUp:(NSEvent *)event {
    NSInteger i = [self footAt:[self convertPoint:event.locationInWindow fromView:nil]];
    if (i < 0) return;
    oh_bar_close();
    self.hover = -1;
    if (chosen) chosen(i == 0 ? 1 : 4);
}

- (void)text:(NSString *)text at:(NSRect)box font:(NSFont *)font color:(NSColor *)color right:(BOOL)right {
    NSMutableParagraphStyle *way = [NSMutableParagraphStyle new];
    way.alignment = right ? NSTextAlignmentRight : NSTextAlignmentLeft;
    way.lineBreakMode = NSLineBreakByTruncatingTail;
    [text drawInRect:box withAttributes:@{NSFontAttributeName: font, NSForegroundColorAttributeName: color, NSParagraphStyleAttributeName: way}];
}

- (void)line:(NSArray *)points in:(NSRect)box top:(double)top color:(NSColor *)color {
    if (points.count < 2 || top <= 0) return;
    NSBezierPath *path = [NSBezierPath bezierPath];
    path.lineWidth = 1.6;
    path.lineJoinStyle = NSLineJoinStyleRound;
    NSPoint end = NSZeroPoint;
    for (NSUInteger i = 0; i < points.count; i++) {
        double v = sqrt(MIN(1, MAX(0, [points[i] doubleValue] / top)));
        end = NSMakePoint(NSMinX(box) + NSWidth(box) * i / (points.count - 1), NSMaxY(box) - NSHeight(box) * v);
        i == 0 ? [path moveToPoint:end] : [path lineToPoint:end];
    }
    [color setStroke];
    [path stroke];
    [[color colorWithAlphaComponent:0.25] setFill];
    [[NSBezierPath bezierPathWithOvalInRect:NSMakeRect(end.x - 5, end.y - 5, 10, 10)] fill];
    [color setFill];
    [[NSBezierPath bezierPathWithOvalInRect:NSMakeRect(end.x - 2.5, end.y - 2.5, 5, 5)] fill];
}

- (void)drawRect:(NSRect)dirty {
    [NSColor.blackColor setFill];
    NSRectFill(self.bounds);
    NSFont *plain = [NSFont systemFontOfSize:12];
    NSFont *small = [NSFont systemFontOfSize:10];
    NSFont *bold = [NSFont systemFontOfSize:10 weight:NSFontWeightSemibold];
    NSFont *big = [NSFont monospacedDigitSystemFontOfSize:14 weight:NSFontWeightSemibold];
    NSFont *digits = [NSFont monospacedDigitSystemFontOfSize:11 weight:NSFontWeightRegular];
    NSColor *white = shade(0xf2f3f5), *soft = shade(0x7d838c), *faint = shade(0x3a3e44), *neon = shade(0xe3e83d), *blue = shade(0x6aa5ea), *rule = shade(0x1f2226);
    [self text:@"In" at:NSMakeRect(EDGE, 10, 20, 18) font:small color:soft right:NO];
    [self text:self.state[@"in"] ?: @"" at:NSMakeRect(EDGE + 16, 7, 100, 20) font:big color:blue right:NO];
    [self text:@"Out" at:NSMakeRect(EDGE + 118, 10, 26, 18) font:small color:soft right:NO];
    [self text:self.state[@"out"] ?: @"" at:NSMakeRect(EDGE + 142, 7, 104, 20) font:big color:neon right:NO];
    NSRect graph = NSMakeRect(EDGE, 34, WIDE - 2 * EDGE - 6, 24);
    [rule setFill];
    NSRectFill(NSMakeRect(NSMinX(graph), NSMaxY(graph), NSWidth(graph), 1));
    double top = MAX([self.state[@"top"] doubleValue], 1);
    [self line:self.state[@"in_line"] in:graph top:top color:blue];
    [self line:self.state[@"out_line"] in:graph top:top color:neon];
    CGFloat col = 54, y = 74, out = WIDE - EDGE - col, in = out - col;
    for (NSDictionary *r in self.rows) {
        if ([r[@"head"] boolValue]) {
            [rule setFill];
            NSRectFill(NSMakeRect(EDGE, y + 2, WIDE - 2 * EDGE, 1));
            [self text:r[@"name"] at:NSMakeRect(EDGE, y + 9, in - EDGE, 14) font:bold color:soft right:NO];
            [self text:@"In/s" at:NSMakeRect(in, y + 9, col, 14) font:bold color:soft right:YES];
            [self text:@"Out/s" at:NSMakeRect(out, y + 9, col, 14) font:bold color:soft right:YES];
            y += HEAD;
            continue;
        }
        NSString *name = r[@"name"];
        if (!name.length) {
            y += ROW;
            continue;
        }
        NSString *file = r[@"icon"];
        NSImage *picture = file.length ? self.pictures[file] : nil;
        if (file.length && !picture) {
            picture = [[NSImage alloc] initWithContentsOfFile:file];
            if (picture) self.pictures[file] = picture;
        }
        if (picture) {
            [picture drawInRect:NSMakeRect(EDGE, y + 3, 15, 15) fromRect:NSZeroRect operation:NSCompositingOperationSourceOver fraction:1 respectFlipped:YES hints:nil];
        } else {
            [faint setFill];
            [[NSBezierPath bezierPathWithOvalInRect:NSMakeRect(EDGE + 5, y + 8, 5, 5)] fill];
        }
        [self text:name at:NSMakeRect(EDGE + 22, y + 3, in - EDGE - 26, 16) font:plain color:white right:NO];
        NSString *a = r[@"in"], *b = r[@"out"];
        [self text:a.length ? a : @"–" at:NSMakeRect(in, y + 4, col, 16) font:digits color:a.length ? blue : faint right:YES];
        [self text:b.length ? b : @"–" at:NSMakeRect(out, y + 4, col, 16) font:digits color:b.length ? neon : faint right:YES];
        y += ROW;
    }
    y += 6;
    [rule setFill];
    NSRectFill(NSMakeRect(EDGE, y, WIDE - 2 * EDGE, 1));
    y += 4;
    NSArray *feet = @[@"Open trmbl", @"Quit trmbl"];
    for (NSInteger i = 0; i < 2; i++) {
        if (self.hover == i) {
            [shade(0x1b1d21) setFill];
            [[NSBezierPath bezierPathWithRoundedRect:NSMakeRect(6, y + 1, WIDE - 12, FOOT - 2) xRadius:5 yRadius:5] fill];
        }
        [self text:feet[i] at:NSMakeRect(EDGE, y + 4, WIDE - 2 * EDGE, 16) font:plain color:white right:NO];
        y += FOOT;
    }
}

- (NSString *)accessibilityLabel {
    NSMutableArray *all = [NSMutableArray arrayWithObject:[NSString stringWithFormat:@"%@ coming in, %@ going out", self.state[@"in"], self.state[@"out"]]];
    for (NSDictionary *r in self.rows) {
        if ([r[@"head"] boolValue] || ![r[@"name"] length]) continue;
        [all addObject:[NSString stringWithFormat:@"%@, %@ in, %@ out", r[@"name"], [r[@"in"] length] ? r[@"in"] : @"nothing", [r[@"out"] length] ? r[@"out"] : @"nothing"]];
    }
    return [all componentsJoinedByString:@". "];
}

- (BOOL)isAccessibilityElement {
    return YES;
}
@end

static void oh_bar_toggle(void);

@interface OHBar : NSObject
@property(nonatomic, strong) NSStatusItem *item;
@property(nonatomic, strong) OHPanel *panel;
@property(nonatomic) oh_bar_callback callback;
@end

@implementation OHBar
- (void)toggle:(id)sender {
    oh_bar_toggle();
}
@end

static OHBar *bar;
static NSPanel *sheet;
static id outside, inside;

static void oh_bar_close(void) {
    [sheet orderOut:nil];
    if (outside) [NSEvent removeMonitor:outside];
    if (inside) [NSEvent removeMonitor:inside];
    outside = nil;
    inside = nil;
    [bar.item.button highlight:NO];
}

static void oh_bar_fit(void) {
    NSButton *button = bar.item.button;
    NSRect at = [button.window convertRectToScreen:[button convertRect:button.bounds toView:nil]];
    NSRect room = button.window.screen.visibleFrame;
    CGFloat tall = bar.panel.whole;
    CGFloat x = MIN(MAX(NSMinX(at), NSMinX(room) + 6), NSMaxX(room) - WIDE - 6);
    [sheet setFrame:NSMakeRect(x, NSMinY(at) - tall - 5, WIDE, tall) display:YES];
}

static void oh_bar_toggle(void) {
    if (sheet.visible) {
        oh_bar_close();
        return;
    }
    oh_bar_fit();
    [sheet orderFrontRegardless];
    [bar.item.button highlight:YES];
    NSEventMask clicks = NSEventMaskLeftMouseDown | NSEventMaskRightMouseDown;
    outside = [NSEvent addGlobalMonitorForEventsMatchingMask:clicks handler:^(__unused NSEvent *e) {
        oh_bar_close();
    }];
    inside = [NSEvent addLocalMonitorForEventsMatchingMask:clicks handler:^NSEvent *(NSEvent *e) {
        if (e.window == sheet) return e;
        BOOL button = e.window == bar.item.button.window;
        oh_bar_close();
        return button ? nil : e;
    }];
}

void oh_bar_place(void) {
    @autoreleasepool {
        NSString *place = @"NSStatusItem Preferred Position trmbl";
        NSUserDefaults *held = NSUserDefaults.standardUserDefaults;
        if ([held objectForKey:place]) return;
        [held setDouble:420 forKey:place];
        [held synchronize];
    }
}

void oh_bar_start(const unsigned char *png, size_t len, oh_bar_callback callback) {
    @autoreleasepool {
        if (bar) return;
        bar = [OHBar new];
        bar.callback = callback;
        chosen = callback;
        bar.item = [NSStatusBar.systemStatusBar statusItemWithLength:NSSquareStatusItemLength];
        bar.item.autosaveName = @"trmbl";
        NSImage *image = [[NSImage alloc] initWithData:[NSData dataWithBytes:png length:len]];
        image.size = NSMakeSize(18, 18);
        image.template = NO;
        bar.item.button.image = image;
        bar.item.button.imagePosition = NSImageOnly;
        bar.item.button.accessibilityLabel = @"trmbl";
        bar.panel = [[OHPanel alloc] initWithFrame:NSMakeRect(0, 0, WIDE, 60)];
        bar.panel.state = @{};
        bar.panel.hover = -1;
        bar.panel.pictures = [NSMutableDictionary new];
        bar.panel.wantsLayer = YES;
        bar.panel.layer.cornerRadius = 10;
        bar.panel.layer.masksToBounds = YES;
        bar.panel.layer.borderWidth = 1;
        bar.panel.layer.borderColor = shade(0x24272b).CGColor;
        sheet = [[NSPanel alloc] initWithContentRect:NSMakeRect(0, 0, WIDE, 60) styleMask:NSWindowStyleMaskBorderless | NSWindowStyleMaskNonactivatingPanel backing:NSBackingStoreBuffered defer:NO];
        sheet.opaque = NO;
        sheet.backgroundColor = NSColor.clearColor;
        sheet.hasShadow = YES;
        sheet.level = NSPopUpMenuWindowLevel;
        sheet.collectionBehavior = NSWindowCollectionBehaviorCanJoinAllSpaces | NSWindowCollectionBehaviorTransient;
        sheet.contentView = bar.panel;
        bar.item.button.target = bar;
        bar.item.button.action = @selector(toggle:);
    }
}

void oh_bar_set(const char *json) {
    @autoreleasepool {
        if (!bar) return;
        NSDictionary *state = [NSJSONSerialization JSONObjectWithData:[NSData dataWithBytes:json length:strlen(json)] options:0 error:nil];
        if (![state isKindOfClass:NSDictionary.class]) return;
        bar.panel.state = state;
        CGFloat tall = bar.panel.whole;
        if (sheet.visible && sheet.frame.size.height != tall) oh_bar_fit();
        bar.panel.needsDisplay = YES;
    }
}

void oh_bar_show(void) {
    [bar.item.button performClick:nil];
}

int oh_bar_render(const char *json, const char *png) {
    @autoreleasepool {
        NSDictionary *state = [NSJSONSerialization JSONObjectWithData:[NSData dataWithBytes:json length:strlen(json)] options:0 error:nil];
        OHPanel *panel = [[OHPanel alloc] initWithFrame:NSMakeRect(0, 0, WIDE, 60)];
        panel.pictures = [NSMutableDictionary new];
        panel.state = state;
        panel.hover = -1;
        [panel setFrameSize:NSMakeSize(WIDE, panel.whole)];
        NSBitmapImageRep *rep = [panel bitmapImageRepForCachingDisplayInRect:panel.bounds];
        [panel cacheDisplayInRect:panel.bounds toBitmapImageRep:rep];
        return [[rep representationUsingType:NSBitmapImageFileTypePNG properties:@{}] writeToFile:@(png) atomically:YES] ? 0 : 1;
    }
}
