// Loaded into KWin by Zenosyne's shortcut daemon. It remembers which
// application windows last had the keyboard, and registers a shortcut with no
// key that gives the keyboard back to the latest of them. The daemon presses
// that shortcut over D-Bus. Zenosyne's panel is a layer surface, which is
// never in the window switcher, so it is never remembered.
(function () {
    // Least recent first.
    const recent = [];

    function switchable(window) {
        return !!window && !window.deleted && !window.skipSwitcher
            && (window.normalWindow || window.dialog);
    }

    function forget(window) {
        const id = String(window.internalId);
        for (let i = recent.length - 1; i >= 0; i--) {
            if (String(recent[i].internalId) === id) recent.splice(i, 1);
        }
    }

    function remember(window) {
        if (!switchable(window)) return;
        forget(window);
        recent.push(window);
        if (recent.length > 50) recent.shift();
    }

    // Until something is activated, the stacking order is the best guess.
    workspace.stackingOrder.forEach(remember);
    remember(workspace.activeWindow);

    workspace.windowActivated.connect(remember);
    workspace.windowRemoved.connect(forget);

    registerShortcut("__SHORTCUT__", "__LABEL__", "", function () {
        for (let i = recent.length - 1; i >= 0; i--) {
            const window = recent[i];
            if (!window.deleted && !window.minimized) {
                workspace.activeWindow = window;
                return;
            }
        }
    });
})();
