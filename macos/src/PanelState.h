#import <Foundation/Foundation.h>

// The controller owns visibility. A panel losing key status is not an outside click.
// Change state before AppKit calls that may synchronously send more notifications.
typedef enum {
    PCShow, PCHide, PCToggle, PCOutside
} PCPanelRequest;

typedef enum {
    PCNoChange, PCOpenPanel, PCClosePanel
} PCPanelChange;

static inline PCPanelChange pcChangePanel(BOOL *open, PCPanelRequest request, BOOL busy) {
    if (busy)
        return PCNoChange;
    BOOL wantOpen = request == PCShow || (request == PCToggle && !*open);
    if (*open == wantOpen)
        return PCNoChange;
    *open = wantOpen;
    return wantOpen ? PCOpenPanel : PCClosePanel;
}
