// Moves a widget while the layout is edited: hold it, drag it onto another
// one's place, let go.
window.__widgetDrag?.abort();
const control = new AbortController();
window.__widgetDrag = control;
const signal = control.signal;
let timer = null, start = null, dragging = null, over = null, at = null, frame = 0, quietUntil = 0;

const clear = () => { clearTimeout(timer); timer = null; start = null; };
const card = element => element?.closest?.('.dash-grid[data-editing="true"] [data-widget]');

const look = () => {
    const found = card(document.elementFromPoint(at.x, at.y))?.dataset.widget ?? null;
    const next = found === dragging ? null : found;
    if (next === over) return;
    over = next;
    dioxus.send({ kind: 'over', id: over });
};

// Near the top or the bottom the page goes along.
const scroll = () => {
    const page = document.querySelector('.dash-body');
    if (!dragging || !page) return;
    const box = page.getBoundingClientRect();
    const edge = 70;
    const by = at.y < box.top + edge ? at.y - box.top - edge
        : at.y > box.bottom - edge ? at.y - box.bottom + edge : 0;
    if (by) {
        page.scrollTop += by / 7;
        look();
    }
    frame = requestAnimationFrame(scroll);
};

document.addEventListener('pointerdown', event => {
    const held = card(event.target);
    if (!held || !event.isPrimary || event.target.closest('button')) return;
    start = { x: event.clientX, y: event.clientY, id: held.dataset.widget };
    timer = setTimeout(() => {
        dragging = start.id; over = null; at = start; timer = null;
        navigator.vibrate?.(20);
        dioxus.send({ kind: 'start', id: dragging });
        frame = requestAnimationFrame(scroll);
    }, 300);
}, { signal });

document.addEventListener('pointermove', event => {
    if (dragging) {
        at = { x: event.clientX, y: event.clientY };
        look();
    } else if (start && Math.hypot(event.clientX - start.x, event.clientY - start.y) > 8) {
        clear();
    }
}, { signal });

const finish = kind => () => {
    clear();
    if (!dragging) return;
    cancelAnimationFrame(frame);
    dragging = null;
    // The tap that ends a move does nothing where it lands.
    quietUntil = Date.now() + 400;
    dioxus.send({ kind });
};
document.addEventListener('pointerup', finish('drop'), { signal });
document.addEventListener('pointercancel', finish('cancel'), { signal });
document.addEventListener('click', event => {
    if (Date.now() < quietUntil) { event.stopPropagation(); event.preventDefault(); }
}, { capture: true, signal });
document.addEventListener('touchmove', event => {
    if (dragging) event.preventDefault();
}, { passive: false, signal });
document.addEventListener('contextmenu', event => {
    if (dragging || timer) event.preventDefault();
}, { signal });
await new Promise(() => {});
