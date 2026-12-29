// Tells back.rs whether something is open that opens and closes in the page's
// own scripts, so that Android's Back closes it: the quick menus' circles, the
// boxes over a wide button in the footer, an event's actions on the timeline, and an event picked by holding it. Those
// scripts send `scriptedmenu` each time.
window.__scriptedMenus?.abort();
const controller = new AbortController(), {signal} = controller;
// A WebView from before popovers does not know their selector.
const popovers = 'popover' in HTMLElement.prototype ? ', [popover]:popover-open' : '';
const opened = () => document.querySelector('.quick-menu[data-open], .hold-menu[data-open]' + popovers)
    ?? document.querySelector('.grid-event.calendar-selection:not(.calendar-draft)');
const tell = () => dioxus.send(Boolean(opened()));
document.addEventListener('scriptedmenu', tell, {signal});
document.addEventListener('toggle', event => {
    if (event.target.matches?.('[popover]')) tell();
}, {signal, capture: true});
window.__scriptedMenus = {
    abort: () => controller.abort(),
    // One that went away with its page never said so, and this answers whether
    // there still was one.
    close() {
        const menu = opened();
        if (menu?.matches('.calendar-selection')) window.__calendarGesture?.saved();
        else if (menu?.matches('[popover]')) menu.hidePopover();
        else if (menu?.matches('.hold-menu')) window.__holdMenu?.close();
        else if (menu) window.__quickMenu?.close();
        return Boolean(menu);
    },
};
await new Promise(() => {});
