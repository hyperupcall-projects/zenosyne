// Pressing and holding a task picks it, and a card is dragged sideways to send
// it off. The browser keeps scrolling up and down by itself, and takes the
// pointer away when it does.
window.__taskGesture?.abort();
const controller = window.__taskGesture = new AbortController(), signal = controller.signal;
const HOLD = 400, SLOP = 10;
let held = null, timer = 0, card = null, quietUntil = 0;
const quiet = ms => { quietUntil = performance.now() + ms; };
const letGo = () => { clearTimeout(timer); held = null; };
function putBack(el) {
    if (!el.isConnected) return;
    el.classList.add('returning');
    el.style.transform = '';
    delete el.dataset.way;
    delete el.dataset.ready;
    setTimeout(() => el.classList.remove('returning'), 200);
}
document.addEventListener('pointerdown', e => {
    if (e.button || !e.isPrimary) return;
    letGo();
    const row = e.target.closest('[data-task-row]');
    if (row && !e.target.closest('button, input, select, .actions-menu')) {
        held = { x: e.clientX, y: e.clientY };
        timer = setTimeout(() => {
            held = null;
            // Letting go after the hold is no tap.
            quiet(5000);
            navigator.vibrate?.(20);
            dioxus.send({ hold: row.dataset.taskRow });
        }, HOLD);
    }
    const el = e.target.closest('[data-task-card]');
    if (el && !e.target.closest('input, select, .actions-menu')) {
        card = { el, id: e.pointerId, x: e.clientX, y: e.clientY, dx: 0, going: false };
    }
}, { signal });
document.addEventListener('pointermove', e => {
    if (held && Math.hypot(e.clientX - held.x, e.clientY - held.y) > SLOP) letGo();
    if (!card || e.pointerId !== card.id) return;
    const { el } = card, across = e.clientX - card.x, down = e.clientY - card.y;
    if (!card.going) {
        if (Math.abs(down) > SLOP && Math.abs(down) >= Math.abs(across)) card = null;
        if (!card || Math.abs(across) <= SLOP) return;
        card.going = true;
        el.setPointerCapture?.(e.pointerId);
    }
    // The last card can't be skipped, so it only gives a little.
    card.stuck = across < 0 && el.dataset.taskCard === 'last';
    card.dx = card.stuck ? across / 5 : across;
    el.style.transform = `translateX(${card.dx}px) rotate(${card.dx / 60}deg)`;
    el.dataset.way = card.dx > 0 ? 'right' : 'left';
    el.dataset.ready = !card.stuck && Math.abs(card.dx) >= el.offsetWidth * +el.dataset.swipeShare;
}, { signal });
function release(e, cancelled) {
    letGo();
    if (quietUntil > performance.now()) quiet(80);
    if (!card || e.pointerId !== card.id) return;
    const { el, dx, going } = card, ready = el.dataset.ready === 'true';
    card = null;
    if (!going) return;
    quiet(80);
    if (cancelled || !ready) return putBack(el);
    dioxus.send({ swipe: dx });
    // Still there: it was not taken, as while another task is being saved.
    setTimeout(() => putBack(el), 400);
}
document.addEventListener('pointerup', e => release(e, false), { signal });
document.addEventListener('pointercancel', e => release(e, true), { signal });
document.addEventListener('contextmenu', e => {
    if (e.target.closest('[data-task-row], [data-task-card]')) e.preventDefault();
}, { signal });
document.addEventListener('click', e => {
    if (performance.now() >= quietUntil) return;
    e.preventDefault();
    e.stopImmediatePropagation();
}, { capture: true, signal });
await new Promise(resolve => signal.addEventListener('abort', resolve));
