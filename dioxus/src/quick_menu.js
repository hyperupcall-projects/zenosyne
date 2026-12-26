// The quick menu's touch handling. Pressing the footer's middle button fans the
// circles out at once; sliding toward one and letting go picks it. A tap leaves
// them open to be tapped instead. Only the look changes here: a pick clicks the
// circle, so Rust has one way in for a slide, a tap, a key and a screen reader.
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
let press = null, pressedAt = -Infinity;

const root = () => document.querySelector('.quick-menu');
const toggle = () => root()?.querySelector('.quick-toggle');
const isOpen = () => root()?.hasAttribute('data-open') ?? false;
const degrees = (dx, dy) => Math.atan2(-dy, dx) * 180 / Math.PI;
const apart = (a, b) => Math.abs((a - b + 540) % 360 - 180);

function setOpen(open) {
    const menu = root();
    if (!menu) return;
    menu.toggleAttribute('data-open', open);
    toggle().setAttribute('aria-expanded', String(open));
    if (!open) { press = null; show(null); }
}
// The circle under the finger, named above the fan where no thumb covers it.
function show(circle, caption = circle?.getAttribute('aria-label') ?? '') {
    const menu = root();
    if (!menu) return;
    for (const other of menu.querySelectorAll('.quick-action')) other.toggleAttribute('data-active', other === circle);
    menu.querySelector('.quick-caption').textContent = caption;
}
// Where the circles rest, from their layout: they may still be fanning out.
function resting() {
    const menu = root(), origin = menu.getBoundingClientRect();
    const center = e => ({element: e, radius: e.offsetWidth / 2,
        x: origin.left + e.offsetLeft + e.offsetWidth / 2, y: origin.top + e.offsetTop + e.offsetHeight / 2});
    const from = center(toggle());
    return [...menu.querySelectorAll('.quick-action')].map(center)
        .map(circle => ({...circle, dx: circle.x - from.x, dy: circle.y - from.y}))
        .map(circle => ({...circle, angle: degrees(circle.dx, circle.dy), reach: Math.hypot(circle.dx, circle.dy)}));
}
function aim(x, y) {
    const dx = x - press.x, dy = y - press.y, distance = Math.hypot(dx, dy);
    if (distance < (press.circle ? CANCEL : PICK)) return null;
    press.slid = true;
    const circles = resting();
    const touched = circles.find(circle => Math.hypot(x - circle.x, y - circle.y) <= circle.radius);
    if (touched) return touched.element;
    // Short of the inner ring the direction is enough, and so it is past the
    // outer one. Between them it is whichever circle is nearer.
    const angle = degrees(dx, dy), reaches = circles.map(circle => circle.reach);
    const scale = Math.min(Math.max(distance, Math.min(...reaches)), Math.max(...reaches)) / distance;
    const off = circle => Math.hypot(dx * scale - circle.dx, dy * scale - circle.dy)
        - (circle.element === press.circle ? STICK : 0);
    const nearest = circles.reduce((best, circle) => off(circle) < off(best) ? circle : best);
    return apart(angle, nearest.angle) <= REACH ? nearest.element : null;
}

const listen = (name, fn, options = {}) => document.addEventListener(name, fn, {signal, ...options});
listen('pointerdown', e => {
    const button = e.target.closest?.('.quick-toggle');
    // A second finger is not primary, so it never takes over from the first.
    if (!button || button.disabled || !e.isPrimary || e.button !== 0) return;
    pressedAt = performance.now();
    press = {id: e.pointerId, x: e.clientX, y: e.clientY, wasOpen: isOpen(), slid: false, circle: null};
    try { button.setPointerCapture(e.pointerId); } catch { /* The pointer is already gone. */ }
    setOpen(true);
});
listen('pointermove', e => {
    if (press?.id !== e.pointerId) return;
    const circle = aim(e.clientX, e.clientY);
    if (circle && circle !== press.circle) {
        navigator.vibrate?.(15);
        window.__motion?.picture(circle);
    }
    press.circle = circle;
    if (press.slid) show(circle, circle ? undefined : 'Cancel');
});
listen('pointerup', e => {
    if (press?.id !== e.pointerId) return;
    const {circle, slid, wasOpen} = press;
    pressedAt = performance.now();
    press = null;
    if (circle?.isConnected && !circle.disabled) circle.click();
    else if (slid || wasOpen) setOpen(false);
});
listen('pointercancel', e => { if (press?.id === e.pointerId) setOpen(false); });
listen('click', e => {
    if (e.target.closest?.('.quick-action, .quick-scrim')) return setOpen(false);
    // A press was dealt with above. What is left is a key or a screen reader.
    if (!e.target.closest?.('.quick-toggle') || performance.now() - pressedAt < 400) return;
    setOpen(!isOpen());
    if (isOpen()) root().querySelector('.quick-action:enabled').focus({preventScroll: true});
});
listen('keydown', e => {
    if (e.key !== 'Escape' || !isOpen()) return;
    setOpen(false);
    toggle().focus({preventScroll: true});
});
listen('contextmenu', e => { if (e.target.closest?.('.quick-menu')) e.preventDefault(); });
window.addEventListener('blur', () => { if (isOpen()) setOpen(false); }, {signal});
window.__quickMenu = {abort() { setOpen(false); controller.abort(); }};
