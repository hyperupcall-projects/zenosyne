// The touch handling of the footer's two quick menus, and of the trackers' own + buttons, which
// are menus of the same kind. Pressing the button fans the circles out, at once or
// after as long as its markup says, which neither a tap nor a slide waits for;
// sliding toward one and letting go picks it. Sliding back, or on past the last
// circles, picks nothing, and so does touching beside them with another finger.
// A tap leaves them open to be tapped instead. A stationary hold on a footer
// button closes its menu on release. A pick clicks the circle, so Rust has one
// way in for a slide, a tap, a key and a screen reader.
window.__quickMenu?.abort();
const controller = new AbortController(), {signal} = controller;
// These are the numbers of zenosyne_core::quick_menu, whose aim() is aim() here.
// How far a finger slides before it picks, and how near it returns to let go.
const PICK = 28, CANCEL = 20;
// How far past the outermost circles a slide still counts, in degrees.
const REACH = 40;
// How much nearer another circle must be to take over, in pixels, so a finger
// resting between two does not flicker.
const STICK = 12;
// How far past a circle's middle a slide lets go of it, when no other is nearer,
// and how near it returns to pick it again.
const LEAVE = 72, RETURN = 60;
// The same hold duration as the task list.
const HOLD = 400;
let press = null, pressedAt = -Infinity;
// The finger whose slide another one cancelled, until it is lifted.
let dropped = null;

const opened = () => document.querySelector('.quick-menu[data-open]');
const toggleOf = menu => menu.querySelector('.quick-toggle');
// The footer's two buttons and the one in the middle of each tracker's bar. That
// of Habits opens a form instead of a menu.
const middleButton = target => target.closest?.('.quick-toggle, .tracker-nav-add');
const isQuickNav = menu => menu.matches('.quick-left, .quick-right');
const degrees = (dx, dy) => Math.atan2(-dy, dx) * 180 / Math.PI;
const apart = (a, b) => Math.abs((a - b + 540) % 360 - 180);

// The one soft tick that a press of these buttons gives.
function tick() {
    if (typeof quickNavHaptic === 'function') quickNavHaptic();
    else navigator.vibrate?.(15);
}
function open(menu) {
    if (opened() === menu) return;
    close();
    menu.setAttribute('data-open', '');
    toggleOf(menu).setAttribute('aria-expanded', 'true');
    told();
    tick();
}
// Android's Back closes it too; see back.rs.
const told = () => document.dispatchEvent(new Event('scriptedmenu'));
// The circles come out under a finger that is still down.
function unfold() {
    const held = press;
    clearTimeout(held.timer);
    held.opened = true;
    open(held.menu);
    press = held;
}
function close() {
    clearTimeout(press?.timer);
    press = null;
    const menu = opened();
    if (!menu) return;
    menu.removeAttribute('data-open');
    toggleOf(menu).setAttribute('aria-expanded', 'false');
    show(menu, null);
    told();
}
// The circle under the finger, named above the fan where no thumb covers it.
function show(menu, circle, cancels = false) {
    menu.toggleAttribute('data-cancels', cancels);
    for (const other of menu.querySelectorAll('.quick-action')) other.toggleAttribute('data-active', other === circle);
    menu.querySelector('.quick-caption').textContent = cancels ? 'Cancel' : circle?.getAttribute('aria-label') ?? '';
}
// The middle of a button or a circle, from its layout: it may still be moving.
function center(menu, element) {
    const origin = menu.getBoundingClientRect();
    return {element, radius: element.offsetWidth / 2, x: origin.left + element.offsetLeft + element.offsetWidth / 2,
        y: origin.top + element.offsetTop + element.offsetHeight / 2};
}
// Where the circles fan out from: a little over the middle of a small button.
function source(menu) {
    const button = center(menu, toggleOf(menu));
    const middle = parseFloat(getComputedStyle(menu).getPropertyValue('--quick-middle')) || button.radius;
    return {x: button.x, y: button.y + button.radius - middle};
}
// Where the circles rest.
function resting(menu) {
    const from = source(menu);
    return [...menu.querySelectorAll('.quick-action')].map(circle => center(menu, circle))
        .map(circle => ({...circle, dx: circle.x - from.x, dy: circle.y - from.y}))
        .map(circle => ({...circle, angle: degrees(circle.dx, circle.dy), reach: Math.hypot(circle.dx, circle.dy)}));
}
function aim(x, y) {
    const dx = x - press.x, dy = y - press.y, distance = Math.hypot(dx, dy);
    if (distance < (press.circle ? CANCEL : PICK)) return null;
    press.slid = true;
    const circles = resting(press.menu), reaches = circles.map(circle => circle.reach);
    // One beside the circle it is on has to be touched well inside its edge.
    const edge = circle => circle.radius - (press.circle && circle.element !== press.circle ? STICK / 2 : 0);
    const touched = circles.find(circle => Math.hypot(x - circle.x, y - circle.y) <= edge(circle));
    if (touched) return touched.element;
    // Short of the inner ring the direction is enough, and so it is past the
    // outer one. Between them it is whichever circle is nearer.
    const angle = degrees(dx, dy);
    const scale = Math.min(Math.max(distance, Math.min(...reaches)), Math.max(...reaches)) / distance;
    const off = circle => Math.hypot(dx * scale - circle.dx, dy * scale - circle.dy)
        - (circle.element === press.circle ? STICK : 0);
    const nearest = circles.reduce((best, circle) => off(circle) < off(best) ? circle : best);
    if (distance >= nearest.reach + (press.circle ? LEAVE : RETURN)) return null;
    return apart(angle, nearest.angle) <= REACH ? nearest.element : null;
}

// Whether a touch is off the half circle that the fan fills.
function beside(menu, x, y) {
    const from = source(menu);
    const circles = resting(menu), edge = Math.max(...circles.map(circle => circle.reach + circle.radius));
    return Math.hypot(x - from.x, y - from.y) > edge;
}

const listen = (name, fn, options = {}) => document.addEventListener(name, fn, {signal, ...options});
listen('pointerdown', e => {
    // A second finger never takes over from the first. Away from the fan it
    // cancels the slide, and on it, where a hand may rest, it does nothing.
    if (press && !e.isPrimary) {
        if (beside(press.menu, e.clientX, e.clientY)) { dropped = press.id; close(); }
        return;
    }
    if (e.isPrimary) dropped = null;
    const button = middleButton(e.target);
    if (!button || button.disabled || !e.isPrimary || e.button !== 0) return;
    if (!button.matches('.quick-toggle')) return tick();
    pressedAt = performance.now();
    const menu = button.closest('.quick-menu'), wasOpen = opened() === menu;
    const wait = parseFloat(getComputedStyle(menu).getPropertyValue('--quick-hold')) || 0;
    press = {menu, id: e.pointerId, x: e.clientX, y: e.clientY, started: e.timeStamp,
        wait, wasOpen, opened: wasOpen, slid: false, circle: null};
    if (!wasOpen && wait) press.timer = setTimeout(unfold, wait);
    else if (!wasOpen) unfold();
    try { button.setPointerCapture(e.pointerId); } catch { /* The pointer is already gone. */ }
});
listen('pointermove', e => {
    if (press?.id !== e.pointerId) return;
    if (!press.opened) {
        if (Math.hypot(e.clientX - press.x, e.clientY - press.y) < PICK) return;
        unfold();
    }
    const circle = aim(e.clientX, e.clientY);
    if (circle && circle !== press.circle) window.__motion?.picture(circle);
    press.circle = circle;
    if (press.slid) show(press.menu, circle, !circle);
});
listen('pointerup', e => {
    if (e.pointerId === dropped) { dropped = null; pressedAt = performance.now(); }
    if (press?.id !== e.pointerId) return;
    // A tap leaves them open, however short it was.
    if (!press.opened) unfold();
    const {menu, circle, slid, started, wait, wasOpen} = press;
    pressedAt = performance.now();
    press = null;
    if (circle?.isConnected && !circle.disabled) circle.click();
    else if (slid || wasOpen || (isQuickNav(menu) && e.timeStamp - started >= wait + HOLD)) close();
});
listen('pointercancel', e => {
    if (e.pointerId === dropped) dropped = null;
    if (press?.id === e.pointerId) close();
});
// Android answers a long press with a harder buzz of its own, half a second after
// the tick. Taking the touch keeps it from becoming one, and from becoming a tap
// too, so what a tap does is done here.
listen('touchstart', e => { if (middleButton(e.target)) e.preventDefault(); }, {passive: false});
listen('touchend', e => {
    const button = middleButton(e.target), touch = e.changedTouches[0];
    if (!button || !button.contains(document.elementFromPoint(touch.clientX, touch.clientY))) return;
    document.activeElement?.blur();
    button.click();
});
// The finger that cancelled a slide touches nothing under the menu with it.
listen('click', e => {
    if (dropped === null) return;
    e.preventDefault();
    e.stopImmediatePropagation();
}, {capture: true});
listen('click', e => {
    if (e.target.closest?.('.quick-action, .quick-scrim')) return close();
    // A press was dealt with above. What is left is a key or a screen reader.
    const menu = e.target.closest?.('.quick-toggle')?.closest('.quick-menu');
    if (!menu || performance.now() - pressedAt < 400) return;
    if (opened() === menu) return close();
    open(menu);
    menu.querySelector('.quick-action:enabled')?.focus({preventScroll: true});
});
listen('keydown', e => {
    const menu = opened();
    if (e.key !== 'Escape' || !menu) return;
    close();
    toggleOf(menu).focus({preventScroll: true});
});
listen('contextmenu', e => { if (e.target.closest?.('.quick-menu')) e.preventDefault(); });
window.addEventListener('blur', close, {signal});
window.__quickMenu = {close, abort() { close(); controller.abort(); }};
