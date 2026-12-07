// Uses the day grid's lifted card, edge handles, and 400 ms hold.
window.__blockRailGesture?.abort();
const controller = new AbortController(), signal = controller.signal;
let pending, timer, selected, drag, frame, quietUntil = 0;
const clearHold = () => { clearTimeout(timer); pending = null; };
function clear() {
    clearHold();
    cancelAnimationFrame(frame);
    frame = null;
    drag = null;
    selected?.source.classList.remove('gesture-source');
    selected?.preview.remove();
    selected = null;
}
function startDrag(id, x, y, edge) {
    const { track, start, end } = selected;
    const thumb = edge === 'end' ? end : start;
    const origin = +track.closest('[data-rail-origin]').dataset.railOrigin;
    const anchor = y - (thumb - origin + track.getBoundingClientRect().top);
    drag = { id, x, y, edge, anchor, moved: false };
}
function begin(target, x, y, id) {
    const edge = target.closest('.calendar-resize')?.dataset.edge;
    if (target.closest('.block-rail-lift') && selected?.source.isConnected) {
        startDrag(id, x, y, edge);
        return;
    }
    const source = target.closest('[data-plan-task]');
    if (!source || source.disabled) { clear(); return; }
    clear();
    pending = { source, x, y, id };
    timer = setTimeout(() => {
        const held = pending;
        if (!held?.source.isConnected) return clearHold();
        const { source } = held;
        const rect = source.getBoundingClientRect();
        const preview = source.cloneNode(true);
        preview.classList.add('calendar-selection', 'block-rail-lift');
        preview.removeAttribute('data-plan-task');
        preview.tabIndex = -1;
        preview.setAttribute('aria-hidden', 'true');
        Object.assign(preview.style, {
            position: 'fixed', zIndex: '2000', inset: 'auto',
            left: rect.left + 'px', top: rect.top + 'px', width: rect.width + 'px', height: rect.height + 'px',
        });
        preview.style.setProperty('--rail-accent', getComputedStyle(source).getPropertyValue('--rail-accent'));
        for (const edge of ['start', 'end']) {
            const handle = document.createElement('span');
            handle.className = 'calendar-resize ' + edge;
            handle.dataset.edge = edge;
            preview.append(handle);
        }
        document.body.append(preview);
        source.classList.add('gesture-source');
        const track = source.closest('[data-plan-stream]');
        selected = { source, track, preview, rect, rail: source.closest('[data-plan-rail]'),
            start: +source.dataset.planStartY, end: +source.dataset.planEndY };
        startDrag(held.id, held.x, held.y);
        quietUntil = performance.now() + 600;
        navigator.vibrate?.(20);
        clearHold();
    }, 400);
}
function update(x, y, id) {
    if (pending?.id === id && Math.hypot(x - pending.x, y - pending.y) > 8) clearHold();
    if (drag?.id !== id || !selected?.source.isConnected) return;
    const delta = y - drag.y;
    if (!drag.moved && Math.hypot(x - drag.x, delta) < 4) return;
    drag.moved = true;
    drag.pointer = { x, y };
    const hit = [...selected.rail.querySelectorAll('[data-plan-stream]')].find(track => {
        const r = track.getBoundingClientRect();
        return x >= r.left && x < r.right && y >= r.top && y < r.bottom;
    });
    const track = hit ?? selected.track;
    const segment = track.closest('[data-rail-origin]');
    const sourceTop = selected.track.getBoundingClientRect().top;
    const origin = +selected.track.closest('[data-rail-origin]').dataset.railOrigin;
    const projected = y - drag.anchor;
    drag.target = +track.dataset.planStream;
    drag.offset = projected - segment.getBoundingClientRect().top + +segment.dataset.railOrigin;
    const r = track.getBoundingClientRect();
    const startY = selected.start - origin + sourceTop;
    const endY = selected.end - origin + sourceTop;
    const top = drag.edge === 'end' ? startY : drag.edge === 'start' ? Math.min(projected, endY - 15) : projected;
    const bottom = drag.edge === 'start' ? endY : drag.edge === 'end' ? Math.max(projected, startY + 15) : top + selected.rect.height;
    selected.preview.style.left = (drag.edge ? selected.track.getBoundingClientRect().left : r.left) + 4 + 'px';
    selected.preview.style.top = top + 'px';
    selected.preview.style.height = bottom - top + 'px';
    if (!frame) frame = requestAnimationFrame(scroll);
}
function scroll() {
    if (!drag?.pointer || !selected?.source.isConnected) {
        frame = null;
        return;
    }
    const { x, y } = drag.pointer;
    const horizontal = selected.rail.querySelector('.block-rail-scroller');
    const vertical = selected.rail.closest('.modal-body');
    const rect = horizontal.getBoundingClientRect();
    const speed = (value, start, end) => value < start + 28 ? -7 : value > end - 28 ? 7 : 0;
    const left = horizontal.scrollLeft;
    const top = vertical?.scrollTop;
    if (!drag.edge) horizontal.scrollLeft += speed(x, rect.left, rect.right);
    if (vertical) {
        const view = vertical.getBoundingClientRect();
        vertical.scrollTop += speed(y, view.top, view.bottom);
    }
    if (horizontal.scrollLeft !== left || vertical?.scrollTop !== top) update(x, y, drag.id);
    frame = requestAnimationFrame(scroll);
}
function finish(id, cancelled) {
    if (pending?.id === id) clearHold();
    if (drag?.id !== id) return;
    const done = drag;
    drag = null;
    quietUntil = performance.now() + 400;
    if (done.moved && !cancelled && selected?.source.isConnected) {
        dioxus.send({ id: selected.source.dataset.planTask, stream: done.target, y: done.offset, edge: done.edge ?? null });
        clear();
    } else if (cancelled) clear();
}
const listen = (name, fn, options = {}) => window.addEventListener(name, fn, { capture: true, signal, ...options });
listen('pointerdown', e => {
    if (e.pointerType !== 'touch' && e.button === 0) begin(e.target, e.clientX, e.clientY, e.pointerId);
});
listen('pointermove', e => { if (e.pointerType !== 'touch') update(e.clientX, e.clientY, e.pointerId); });
listen('pointerup', e => { if (e.pointerType !== 'touch') finish(e.pointerId, false); });
listen('pointercancel', e => { if (e.pointerType !== 'touch') finish(e.pointerId, true); });
listen('touchstart', e => {
    if (e.touches.length !== 1) return clear();
    const t = e.changedTouches[0];
    begin(e.target, t.clientX, t.clientY, t.identifier);
    if (drag) e.preventDefault();
}, { passive: false });
listen('touchmove', e => {
    for (const t of e.changedTouches) update(t.clientX, t.clientY, t.identifier);
    if (drag) e.preventDefault();
}, { passive: false });
listen('touchend', e => {
    for (const t of e.changedTouches) finish(t.identifier, false);
});
listen('touchcancel', () => clear());
listen('contextmenu', e => { if (e.target.closest('[data-plan-task]')) e.preventDefault(); });
listen('click', e => {
    if (e.detail && performance.now() < quietUntil && e.target.closest('[data-plan-task]')) {
        e.preventDefault();
        e.stopImmediatePropagation();
    }
});
listen('keydown', e => { if (e.key === 'Escape') clear(); });
listen('scroll', () => { if (selected && !drag) clear(); }, { passive: true });
listen('blur', e => { if (e.target === window) clear(); });
window.__blockRailGesture = { abort() { clear(); controller.abort(); } };
await new Promise(() => {});
