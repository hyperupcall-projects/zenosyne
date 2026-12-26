// Touch events keep scrolling natural until a hold or pinch arms. Pointer events
// cover mouse/pen; touch has its own path to avoid native pointercancel on pan.
window.__calendarGesture?.abort();
const controller = new AbortController(), signal = controller.signal;
let pending = null, timer = null, selected = null, drag = null, quietUntil = 0, raf = 0;
let pinch = null, pinching = false;
let alarmDrag = null, alarmTap = null;
let swipe = null;
const cornerOverrides = new Set();
let zoom = +(document.documentElement.style.getPropertyValue('--calendar-zoom') || 1);
// Only the timeline's vertical geometry scales; text and controls stay readable.
const MIN_ZOOM = 0.5, MAX_ZOOM = 3;
// A new range starts on a quarter hour and lasts an hour until it is adjusted.
const DRAFT_SNAP = 15, DRAFT_MINUTES = 60;
function setZoom(value) {
    if (!Number.isFinite(value)) return;
    value = Math.max(MIN_ZOOM, Math.min(MAX_ZOOM, value));
    if (value === zoom) return;
    settle();
    const anchors = [...document.querySelectorAll('.timeline-scroll')].filter(scroller => !scroller.closest('[data-swipe-preview]')).map(scroller => {
        const timeline = scroller.querySelector('.timeline');
        const rect = scroller.getBoundingClientRect();
        const center = (rect.top + rect.bottom) / 2;
        return timeline && { scroller, timeline, center, fraction: (center - timeline.getBoundingClientRect().top) / timeline.clientHeight };
    }).filter(Boolean);
    zoom = value;
    document.documentElement.style.setProperty('--calendar-zoom', zoom);
    if (selected) render();
    for (const {scroller, timeline, center, fraction} of anchors) {
        scroller.scrollTop += timeline.getBoundingClientRect().top + fraction * timeline.clientHeight - center;
    }
}
const grids = () => [...document.querySelectorAll('.grid[data-calendar-day]')]
    .filter(grid => !grid.closest('[data-swipe-preview]'));
// The held event first, then any others held after it to move them together.
const members = () => selected ? [selected, ...(selected.others || [])] : [];
const clearHold = () => { clearTimeout(timer); timer = null; pending = null; };
// `quiet` is for when Rust already knows the draft is gone or being replaced.
function deselect(quiet) {
    clearHold(); cancelAnimationFrame(raf); raf = 0; drag = null;
    if (!selected) return;
    const draft = selected.draft;
    clearCorners();
    for (const member of members()) {
        member.source?.classList.remove('gesture-source');
        member.preview.remove();
    }
    selected = null;
    if (draft && !quiet) dioxus.send({cancel_range: true});
    told();
}
// Android's Back lets go of a selection too; see back.rs.
const told = () => document.dispatchEvent(new Event('scriptedmenu'));
// Scrolling, zooming and leaving the app keep a draft; only its unfinished drag is dropped.
function settle() {
    if (!selected?.draft) return deselect();
    clearHold(); cancelAnimationFrame(raf); raf = 0;
    if (drag) { drag = null; revertDraft(); }
}
function revertDraft() {
    const s = selected;
    s.startDelta = 0; s.endDelta = 0;
    if (s.preview.parentNode !== s.grid) s.grid.append(s.preview);
    render(); publishDraft();
}
function publishDraft() {
    const s = selected, grid = s.preview.parentNode;
    const range = {range_day: grid.dataset.calendarDay, hour_start: +grid.dataset.hourStart,
        range_start: s.start + s.startDelta, range_end: s.end + s.endDelta};
    const sent = JSON.stringify(range);
    if (sent !== s.sent) { s.sent = sent; dioxus.send(range); }
}
// The confirmation bar shortens the grid, which can cover a range held near the bottom.
function revealDraft() {
    if (!selected?.draft || drag) return;
    const scroller = selected.grid.closest('.timeline-scroll');
    const view = scroller.getBoundingClientRect(), box = selected.preview.getBoundingClientRect();
    // Leave room for the handles and time label outside the range.
    const above = view.top + 44 - box.top, below = box.bottom + 44 - view.bottom;
    if (above > 0) scroller.scrollTop -= above;
    else if (below > 0) scroller.scrollTop += Math.min(below, -above);
}
// The held event's times and identity, read from its block on the grid.
const eventFields = source => ({
    source, start: +source.dataset.startMin, end: +source.dataset.endMin,
    id: source.dataset.calendarEvent, calendar: source.dataset.eventCalendar,
    before_start: +source.dataset.beforeStart, before_end: +source.dataset.beforeEnd });
function clonePreview(source) {
    const preview = source.cloneNode(true);
    preview.removeAttribute('disabled');
    preview.removeAttribute('data-calendar-event');
    source.classList.add('gesture-source');
    return preview;
}
function select(source) {
    deselect();
    lift(clonePreview(source), source.closest('.grid'), 'Selected event. Drag to move, or drag the start and end handles to resize.',
        {...eventFields(source), duration: +source.dataset.duration});
}
// Holding another event while one is selected adds it, and the group moves
// together. Only their starts change, so the selection loses its handles and
// time label.
function extend(source) {
    const s = selected;
    if (!s.multi) {
        s.multi = true;
        for (const element of s.preview.querySelectorAll('[data-resize], .calendar-drag-time')) element.remove();
        s.when = null;
    }
    const grid = source.closest('.grid');
    const member = {...eventFields(source), preview: clonePreview(source), grid};
    member.preview.classList.add('calendar-selection');
    s.others.push(member);
    grid.append(member.preview);
    const all = members();
    for (const {preview} of all) {
        preview.setAttribute('aria-label', `${all.length} selected events. Drag any of them to move them together.`);
    }
    render();
    navigator.vibrate?.(20);
    return member;
}
function drawDraft(grid, y) {
    deselect(true);
    const held = (y - grid.getBoundingClientRect().top) / grid.clientHeight * 1440;
    const start = Math.max(0, Math.min(1440 - DRAFT_MINUTES, Math.floor(held / DRAFT_SNAP) * DRAFT_SNAP));
    const preview = document.createElement('div');
    preview.className = 'grid-event calendar-draft';
    lift(preview, grid, 'New time range. Drag to move, or drag the start and end handles to resize.',
        {draft: true, start, end: start + DRAFT_MINUTES});
    publishDraft();
}
function lift(preview, grid, description, fields) {
    preview.classList.add('calendar-selection');
    preview.setAttribute('aria-label', description);
    for (const [edge, label] of [['start', 'Adjust start'], ['end', 'Adjust end']]) {
        // A day boundary is not an event edge.
        if (edge === 'start' ? fields.start < 0 : fields.end > 1440) continue;
        const handle = document.createElement('span');
        handle.className = 'calendar-resize ' + edge;
        handle.dataset.resize = edge;
        handle.setAttribute('aria-label', label);
        preview.append(handle);
    }
    const when = document.createElement('span');
    when.className = 'calendar-drag-time'; when.setAttribute('role', 'status');
    preview.append(when);
    selected = { ...fields, preview, grid, when, startDelta: 0, endDelta: 0, saving: false, others: [] };
    grid.append(preview);
    render();
    told();
    navigator.vibrate?.(20);
}
const clockParts = (minutes, grid = selected.grid) => {
    const total = ((minutes + +grid.dataset.hourStart * 60) % 1440 + 1440) % 1440;
    const hour = Math.floor(total / 60), minute = total % 60;
    const pad = n => String(n).padStart(2, '0');
    const mode = grid.dataset.clock;
    if (mode === '24') return [`${pad(hour)}:${pad(minute)}`, ''];
    const twelve = (hour + 11) % 12 + 1;
    const pm = hour >= 12;
    if (mode === 'compact') {
        return [minute === 0 ? String(twelve) : `${twelve}:${pad(minute)}`, pm ? 'p' : 'a'];
    }
    return [`${twelve}:${pad(minute)}`, pm ? 'PM' : 'AM'];
};
const clock = (minutes, grid = selected.grid) => {
    const [time, period] = clockParts(minutes, grid);
    return time + period;
};
const clockRange = (start, end, grid = selected.grid) => {
    const [startTime, startPeriod] = clockParts(start, grid);
    const [endTime, endPeriod] = clockParts(end, grid);
    const left = startPeriod === endPeriod ? startTime : startTime + startPeriod;
    return `${left} – ${endTime}${endPeriod}`;
};
const placingAlarm = () => document.querySelector('.alarm-placement-bar');
function alarmAt(grid, y) {
    const minute = Math.max(0, Math.min(1439, Math.round((y - grid.getBoundingClientRect().top) / grid.clientHeight * 1440)));
    const needle = document.querySelector('.alarm-needle');
    if (needle?.parentNode === grid) {
        needle.style.top = minute / 1440 * 100 + '%';
        needle.dataset.minute = String(minute);
        needle.setAttribute('aria-valuenow', String(minute));
        needle.querySelector('.alarm-needle-time').textContent = clock(minute, grid);
    }
    dioxus.send({alarm_day: grid.dataset.calendarDay, hour_start: +grid.dataset.hourStart, minute});
}
function render() {
    const s = selected;
    for (const member of members()) {
        const start = Math.max(0, member.start + s.startDelta), end = Math.min(1440, member.end + s.endDelta);
        const height = member.grid.clientHeight;
        member.preview.style.top = start / 1440 * height + 'px';
        member.preview.style.height = Math.max(22, (end - start) / 1440 * height) + 'px';
    }
    if (s.when) {
        s.when.classList[s.start + s.startDelta < 45 ? 'add' : 'remove']('below');
        s.when.textContent = clockRange(s.start + s.startDelta, s.end + s.endDelta);
    }
    if (!s.draft) renderCorners();
}
function clearCorners() {
    for (const element of cornerOverrides) element.style.removeProperty('--gesture-corners');
    cornerOverrides.clear();
}
// Read the visible boxes, including the preview in its current day, before
// writing styles. The dimmed source is only a placeholder for the held event.
function renderCorners() {
    const days = grids().map(grid => [...grid.querySelectorAll('.grid-event, .grid-travel')]
        .filter(element => !element.classList.contains('gesture-source'))
        .map(element => ({element, rect: element.getBoundingClientRect()})));
    const epsilon = 0.5; // Subpixel rounding must not break an aligned edge.
    for (const boxes of days) for (const {element, rect} of boxes) {
        const joined = [false, false, false, false];
        for (const other of boxes) {
            if (other.element === element) continue;
            const r = other.rect;
            const left = r.left <= rect.left + epsilon && rect.left < r.right - epsilon;
            const right = r.left + epsilon < rect.right && rect.right <= r.right + epsilon;
            if (Math.abs(r.bottom - rect.top) <= epsilon) {
                joined[0] ||= left; joined[1] ||= right;
            }
            if (Math.abs(r.top - rect.bottom) <= epsilon) {
                joined[3] ||= left; joined[2] ||= right;
            }
        }
        element.style.setProperty('--gesture-corners', joined.map(value => value ? '0px' : 'var(--event-radius)').join(' '));
        cornerOverrides.add(element);
    }
}
function begin(target, x, y, id) {
    if (selected?.saving || document.querySelector('.modal-backdrop')) return;
    if (placingAlarm()) {
        deselect();
        const grid = target.closest('.grid[data-calendar-day]');
        if (!grid) return;
        const needle = target.closest('.alarm-needle');
        if (needle) {
            // Preserve where the finger grabbed the 44px target to avoid a jump.
            alarmDrag = {id, grid, offset: y - grid.getBoundingClientRect().top - +needle.dataset.minute / 1440 * grid.clientHeight};
        } else {
            alarmTap = {id, grid, x, y};
        }
        return;
    }
    const handle = target.closest('[data-resize]');
    // Any event in the selection drags the whole selection.
    const member = members().find(member => member.preview.contains(target));
    if (member) {
        drag = { x, y, id, mode: handle?.dataset.resize || 'move', grid: member.grid,
            startDelta: selected.startDelta, endDelta: selected.endDelta, scroll: member.grid.getBoundingClientRect().top };
        quietUntil = Date.now() + 600;
        return;
    }
    // Completing a task is a tap. It must not select or drag the event.
    if (target.closest('.event-check, .timeline-controls, .timeline-action-menu')) return;
    // A draft stays while the grid scrolls under it; a tap on the grid dismisses it.
    const draft = selected?.draft;
    const grid = target.closest('.grid[data-calendar-day]');
    const movable = target.closest('[data-calendar-event][data-draggable="true"]');
    const source = movable && (movable.disabled || movable.dataset.sending === 'true') ? null : movable;
    // Holding another event while events are selected adds it to them; a tap
    // on it still dismisses the selection.
    const extending = !!(selected && !draft && source);
    if (!draft && !extending) deselect();
    const empty = grid && !target.closest('.grid-event, .grid-travel, .alarm-tap');
    if (!source && !empty && !(draft && grid)) return;
    pending = { source, grid: empty ? grid : null, x, y, id, dismiss: draft && !!grid, extend: extending };
    timer = setTimeout(() => {
        const p = pending;
        if (!(p?.source || p?.grid)?.isConnected) return clearHold();
        let held;
        // Letting go after the hold is no longer a tap that dismisses.
        const extending = p.extend; p.extend = false;
        if (extending && selected && !selected.draft && !selected.saving) held = extend(p.source);
        else if (p.source) held = (select(p.source), selected);
        else held = (drawDraft(p.grid, p.y), selected);
        drag = { x: p.x, y: p.y, id: p.id, mode: 'move', grid: held.grid,
            startDelta: selected.startDelta, endDelta: selected.endDelta, scroll: held.grid.getBoundingClientRect().top };
        quietUntil = Date.now() + 600;
    }, 400);
}
function update(x, y, id) {
    if (alarmDrag?.id === id) {
        if (!placingAlarm() || !alarmDrag.grid.isConnected) { alarmDrag = null; return; }
        alarmDrag.lastX = x; alarmDrag.lastY = y;
        // Stay within this needle's day; tap another column to select its day.
        alarmAt(alarmDrag.grid, y - alarmDrag.offset);
        if (!raf) raf = requestAnimationFrame(autoScroll);
        return;
    }
    if (alarmTap?.id === id && Math.hypot(x - alarmTap.x, y - alarmTap.y) > 8) alarmTap = null;
    if (members().some(member => !(member.source || member.grid).isConnected)) return deselect();
    if (!drag) {
        if (pending && Math.hypot(x - pending.x, y - pending.y) > 8) clearHold();
        return;
    }
    if (drag.id !== id || !selected) return;
    drag.lastX = x; drag.lastY = y;
    const s = selected;
    const delta = Math.round((y - drag.y + drag.scroll - drag.grid.getBoundingClientRect().top) / drag.grid.clientHeight * 1440 / 5) * 5;
    if (drag.mode === 'move') {
        const columns = grids(), all = members();
        const target = columns.find(grid => { const r = grid.getBoundingClientRect(); return x >= r.left && x <= r.right; }) || drag.grid;
        let days = columns.indexOf(target) - columns.indexOf(drag.grid);
        // Every selected event needs a visible day to go to.
        const column = (member, days) => columns[columns.indexOf(member.grid) + days];
        if (all.some(member => !column(member, days))) days = (s.dayDelta || 0) / 1440;
        // None of them may leave its day's window.
        const lower = Math.max(...all.map(member => -Math.max(0, member.start)));
        const upper = Math.min(...all.map(member => 1440 - Math.min(1440, member.end)));
        const shift = Math.max(lower, Math.min(upper, delta));
        s.startDelta = shift; s.endDelta = shift;
        s.dayDelta = days * 1440;
        for (const member of all) {
            const to = column(member, days);
            if (to && member.preview.parentNode !== to) to.append(member.preview);
        }
    } else if (drag.mode === 'start') {
        s.startDelta = Math.max(-Math.max(0, s.start), Math.min(s.end - s.start + s.endDelta - 5, drag.startDelta + delta));
    } else {
        s.endDelta = Math.min(1440 - Math.min(1440, s.end), Math.max(5 - (s.end - s.start) + s.startDelta, drag.endDelta + delta));
    }
    render();
    if (s.draft) publishDraft();
    if (!raf) raf = requestAnimationFrame(autoScroll);
}
function autoScroll() {
    raf = 0;
    const active = alarmDrag || (selected && drag);
    if (!active || active.lastY === undefined) return;
    const scroller = active.grid.closest('.timeline-scroll'), r = scroller.getBoundingClientRect();
    const speed = active.lastY < r.top + 44 ? -8 : active.lastY > r.bottom - 44 ? 8 : 0;
    if (speed) {
        scroller.scrollTop += speed;
        update(active.lastX, active.lastY, active.id);
    }
}
function finish(cancelled, id) {
    const dismissed = !cancelled && pending?.dismiss && pending.id === id;
    // A tap on another event lets go of the selection and opens that event.
    const tapped = !cancelled && pending?.extend && pending.id === id;
    clearHold();
    if (dismissed) { quietUntil = Date.now() + 600; return deselect(); }
    if (tapped) return deselect();
    if (alarmTap?.id === id) {
        if (!cancelled && placingAlarm()) alarmAt(alarmTap.grid, alarmTap.y);
        alarmTap = null;
        quietUntil = Date.now() + 600;
    }
    if (alarmDrag?.id === id) {
        alarmDrag = null; cancelAnimationFrame(raf); raf = 0;
        quietUntil = Date.now() + 600;
    }
    if (!drag || drag.id !== id) return;
    quietUntil = Date.now() + 600;
    cancelAnimationFrame(raf); raf = 0; drag = null;
    const s = selected;
    if (s?.draft) {
        if (cancelled) return revertDraft();
        // Later drags measure from here, as nothing is saved between them.
        s.start += s.startDelta; s.end += s.endDelta;
        s.startDelta = 0; s.endDelta = 0;
        s.grid = s.preview.parentNode;
        return revealDraft();
    }
    if (cancelled) return deselect();
    const start_delta = s.startDelta + (s.dayDelta || 0), end_delta = s.endDelta + (s.dayDelta || 0);
    if (!start_delta && !end_delta) return; // Keep handles after a stationary hold.
    s.saving = true;
    for (const member of members()) member.preview.classList.add('saving');
    if (s.when) s.when.textContent = 'Saving…';
    const change = member => ({ id: member.id, calendar: member.calendar,
        before_start: member.before_start, before_end: member.before_end, start_delta, end_delta });
    dioxus.send(s.multi ? {moves: members().map(change)} : change(s));
}
const distance = (a, b) => Math.hypot(a.clientX - b.clientX, a.clientY - b.clientY);
function startPinch(e) {
    if (e.touches.length !== 2 || selected?.saving || document.querySelector('.modal-backdrop')) return;
    const [a, b] = e.touches;
    const scroller = a.target.closest('.timeline-scroll');
    if (!scroller || b.target.closest('.timeline-scroll') !== scroller) return;
    const timeline = scroller.querySelector('.timeline');
    const span = distance(a, b);
    if (!timeline || span < 1) return;
    alarmDrag = null; alarmTap = null;
    settle();
    pinching = true;
    const midpoint = (a.clientY + b.clientY) / 2;
    pinch = { scroller, timeline, ids: [a.identifier, b.identifier], span, zoom,
        // A fraction of the day survives both scaling and midpoint movement.
        anchor: (midpoint - timeline.getBoundingClientRect().top) / timeline.clientHeight };
}
function movePinch(e) {
    if (!pinch || e.touches.length !== 2) return;
    const [a, b] = pinch.ids.map(id => [...e.touches].find(t => t.identifier === id));
    if (!a || !b || !pinch.timeline.isConnected) { pinch = null; return; }
    zoom = Math.max(MIN_ZOOM, Math.min(MAX_ZOOM, pinch.zoom * distance(a, b) / pinch.span));
    document.documentElement.style.setProperty('--calendar-zoom', zoom);
    if (selected) render();
    const {scroller, timeline, anchor} = pinch;
    const midpoint = (a.clientY + b.clientY) / 2;
    scroller.scrollTop += timeline.getBoundingClientRect().top + anchor * timeline.clientHeight - midpoint;
}
function finishPinch() {
    pinch = null;
    if (!pinching) return;
    pinching = false;
    quietUntil = Date.now() + 600;
    // Refit event labels once, keeping the native bridge out of animation frames.
    dioxus.send({zoom});
}
function clearSwipe() {
    if (!swipe) return;
    const {surface, timer, observer} = swipe;
    clearTimeout(timer);
    observer?.disconnect();
    surface.classList.remove('calendar-swiping', 'calendar-swipe-settling');
    surface.style.removeProperty('--calendar-swipe-x');
    surface.style.removeProperty('--calendar-swipe-duration');
    swipe = null;
}
function beginSwipe(target, touch) {
    if (swipe?.settling || drag || placingAlarm() || selected?.saving || document.querySelector('.modal-backdrop')) return;
    const surface = target.closest('[data-calendar-swipe]');
    if (!surface || target.closest('[data-swipe-preview]')) return;
    const key = surface.dataset.calendarSwipe;
    swipe = {surface, key, id: touch.identifier, x: touch.clientX, y: touch.clientY,
        lastX: touch.clientX, lastTime: performance.now(), speed: 0, offset: 0};
}
const swipeScroller = '.timeline-scroll, .full-month';
function moveSwipe(event, touch) {
    const s = swipe;
    if (!s || s.settling || s.id !== touch.identifier) return false;
    if (!s.surface.isConnected || s.surface.dataset.calendarSwipe !== s.key || drag || selected?.saving ||
        placingAlarm() || document.querySelector('.modal-backdrop') || !event.cancelable) {
        clearSwipe();
        return false;
    }
    const dx = touch.clientX - s.x, dy = touch.clientY - s.y;
    if (!s.distance) {
        if (Math.hypot(dx, dy) < 9) return false;
        if (Math.abs(dx) < 1.2 * Math.abs(dy)) { clearSwipe(); return false; }
        const columns = s.surface.querySelector('.timeline .planner-swipe-window');
        s.distance = columns ? columns.getBoundingClientRect().width / +s.surface.dataset.days : s.surface.clientWidth;
        if (!s.distance) { clearSwipe(); return false; }
        const current = s.surface.querySelector('.calendar-swipe-page:not([data-swipe-preview])');
        s.scroller = (current || s.surface).querySelector(swipeScroller);
        for (const preview of s.surface.querySelectorAll('.calendar-swipe-page[data-swipe-preview]')) {
            const scroller = preview.querySelector(swipeScroller);
            if (scroller && s.scroller) scroller.scrollTop = s.scroller.scrollTop;
        }
        deselect();
        s.surface.classList.add('calendar-swiping');
    }
    event.preventDefault();
    const now = performance.now();
    s.speed = (touch.clientX - s.lastX) / Math.max(1, now - s.lastTime);
    s.lastTime = now;
    s.lastX = touch.clientX;
    s.offset = Math.max(-s.distance, Math.min(s.distance, dx));
    s.surface.style.setProperty('--calendar-swipe-x', `${s.offset}px`);
    return true;
}
function finishSwipe(cancelled, id) {
    const s = swipe;
    if (!s || s.id !== id || s.settling) return false;
    if (!s.distance || !s.surface.isConnected || s.surface.dataset.calendarSwipe !== s.key) {
        clearSwipe();
        return false;
    }
    const flick = Math.abs(s.offset) >= Math.min(25, s.distance * .2) &&
        performance.now() - s.lastTime < 80 && Math.sign(s.offset) * s.speed > .45;
    const commit = !cancelled && (Math.abs(s.offset) >= Math.min(100, s.distance * .32) || flick);
    const duration = matchMedia('(prefers-reduced-motion: reduce)').matches ? 0 : 180;
    s.settling = true;
    quietUntil = Date.now() + duration + 250;
    s.surface.style.setProperty('--calendar-swipe-duration', `${duration}ms`);
    s.surface.classList.add('calendar-swipe-settling');
    s.surface.style.setProperty('--calendar-swipe-x', `${commit ? Math.sign(s.offset) * s.distance : 0}px`);
    s.timer = setTimeout(() => {
        if (!commit || !s.surface.isConnected || s.surface.dataset.calendarSwipe !== s.key) return clearSwipe();
        // Keep the destination in place until Dioxus updates the date and
        // its children together. Reset the track before the browser paints.
        const scrollTop = s.scroller?.scrollTop;
        s.observer = new MutationObserver(() => {
            if (s.surface.isConnected && s.surface.dataset.calendarSwipe === s.key) return;
            clearSwipe();
            if (s.scroller?.isConnected) s.scroller.scrollTop = scrollTop;
        });
        s.observer.observe(s.surface, {attributes: true, attributeFilter: ['data-calendar-swipe']});
        s.timer = setTimeout(clearSwipe, 500);
        dioxus.send({swipe_key: s.key, forward: s.offset < 0});
    }, duration);
    return true;
}
document.addEventListener('touchstart', e => {
    if (e.touches.length > 1) {
        clearSwipe();
        alarmDrag = null; alarmTap = null;
        startPinch(e);
        if (pinching) { e.preventDefault(); pinch = e.touches.length === 2 ? pinch : null; }
        settle(); return;
    }
    if (pinching) { e.preventDefault(); return; }
    if (e.touches.length !== 1) { settle(); return; }
    if (swipe?.settling && swipe.surface.contains(e.target)) { e.preventDefault(); return; }
    const t = e.changedTouches[0];
    begin(e.target, t.clientX, t.clientY, t.identifier);
    beginSwipe(e.target, t);
}, {signal, passive: false});
document.addEventListener('touchmove', e => {
    if (pinching) { e.preventDefault(); movePinch(e); return; }
    const swiping = [...e.touches].find(t => t.identifier === swipe?.id);
    if (swiping && moveSwipe(e, swiping)) return;
    const t = [...e.touches].find(t => t.identifier === (alarmDrag?.id ?? alarmTap?.id ?? drag?.id ?? pending?.id));
    if (!t) return;
    if (drag || alarmDrag) e.preventDefault();
    update(t.clientX, t.clientY, t.identifier);
}, {signal, passive: false});
for (const type of ['touchend', 'touchcancel']) document.addEventListener(type, e => {
    if (pinching) {
        pinch = null;
        if (!e.touches.length) finishPinch();
        return;
    }
    for (const t of e.changedTouches) {
        if (!finishSwipe(type === 'touchcancel', t.identifier)) finish(type === 'touchcancel', t.identifier);
    }
}, {signal});
document.addEventListener('pointerdown', e => {
    if (e.pointerType !== 'touch' && e.button === 0) begin(e.target, e.clientX, e.clientY, e.pointerId);
}, {signal});
document.addEventListener('pointermove', e => { if (e.pointerType !== 'touch') update(e.clientX, e.clientY, e.pointerId); }, {signal});
for (const type of ['pointerup', 'pointercancel']) document.addEventListener(type, e => {
    if (e.pointerType !== 'touch') finish(type === 'pointercancel', e.pointerId);
}, {signal});
document.addEventListener('click', e => {
    // Confirm and Cancel must respond immediately, including just after a drag.
    if (e.target.closest('.placement-bar')) return;
    if (placingAlarm() && !document.querySelector('.modal-backdrop') && e.target.closest('.grid[data-calendar-day]')) {
        e.preventDefault(); e.stopImmediatePropagation(); return;
    }
    if (pinching || Date.now() < quietUntil || e.target.closest('.calendar-selection')) { e.preventDefault(); e.stopImmediatePropagation(); }
}, {signal, capture: true});
document.addEventListener('contextmenu', e => { if (pending || selected || alarmDrag) e.preventDefault(); }, {signal});
document.addEventListener('keydown', e => {
    if (document.querySelector('.modal-backdrop')) return;
    if (e.key === 'Escape') {
        deselect(); alarmDrag = null; alarmTap = null;
        if (placingAlarm()) dioxus.send({cancel_alarm: true});
    }
    const needle = e.target.closest('.alarm-needle');
    if (!needle || !placingAlarm()) return;
    const delta = {ArrowUp: -1, ArrowDown: 1, PageUp: -60, PageDown: 60}[e.key];
    if (delta === undefined) return;
    e.preventDefault();
    const grid = needle.closest('.grid[data-calendar-day]');
    alarmAt(grid, grid.getBoundingClientRect().top + (+needle.dataset.minute + delta) / 1440 * grid.clientHeight);
}, {signal});
window.addEventListener('blur', () => { clearSwipe(); finishPinch(); settle(); alarmDrag = null; alarmTap = null; }, {signal});
window.addEventListener('resize', clearSwipe, {signal});
window.__calendarGesture = { setZoom, saved: () => deselect(), revealDraft,
    dismissDraft: () => { if (selected?.draft) deselect(true); },
    abort: () => { clearSwipe(); finishPinch(); deselect(true); alarmDrag = null; alarmTap = null; controller.abort(); } };
await new Promise(() => {});
