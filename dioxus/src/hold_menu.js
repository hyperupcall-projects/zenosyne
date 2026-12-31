
// The touch handling of the boxes over the footer's wide buttons. It runs after
// quick_menu.js in the same script, and shares its listeners, its tick and what
// tells Android's Back. A tap does what the button does. Holding it, or sliding up
// from it, opens the boxes; so do a right click and the menu key. Slide to a box
// and let go to pick it, or lift and then tap one. A pick clicks the box, so Rust
// has one way in for a slide, a tap, a key and a screen reader.
//
// This is a function and not only a block: the script is not strict, where a
// function in a block also takes the place of one with its name outside, and
// quick_menu.js has an open() and a close() of its own.
(() => {
    let press = null;
    // The button that was just tapped and its boxes, while the tap is shown.
    let tapped = null;
    // The press that has just ended was no tap, whatever the browser makes of it.
    let taken = false;

    // The numbers of zenosyne_core::hold_menu, from the stylesheet, and from the
    // menu's own markup how long its button is held.
    const measure = (name, of = document.documentElement) =>
        parseFloat(getComputedStyle(of).getPropertyValue(`--hold-${name}`));
    const opened = () => document.querySelector('.hold-menu[data-open]');
    const buttonOf = menu => document.querySelector(`[data-hold="${menu.id}"]`);
    const rowsOf = menu => [...menu.querySelectorAll('.hold-row')];

    function open(menu) {
        menu.removeAttribute('data-pressing');
        menu.setAttribute('data-open', '');
        // It becomes as plain as the boxes that stand on it.
        const button = buttonOf(menu);
        button?.removeAttribute('data-pressed');
        button?.setAttribute('data-held', '');
        told();
        tick();
    }
    // Lets go of the press. The shadow goes back down if nothing has opened.
    function drop() {
        if (!press) return;
        clearTimeout(press.timer);
        press.menu.removeAttribute('data-pressing');
        press.button.removeAttribute('data-pressed');
        press = null;
    }
    // Shades the button for a tap, in place of what the shadow had risen. Without its
    // mark it fades again.
    function shade({menu, button}) {
        unshade();
        const parts = [menu, button];
        for (const part of parts) part.setAttribute('data-tapped', '');
        tapped = {parts, timer: setTimeout(unshade, 90)};
    }
    function unshade() {
        clearTimeout(tapped?.timer);
        for (const part of tapped?.parts ?? []) part.removeAttribute('data-tapped');
        tapped = null;
    }
    function close() {
        drop();
        const menu = opened();
        if (!menu) return;
        menu.removeAttribute('data-open');
        show(menu, null);
        document.querySelector('[data-held]')?.removeAttribute('data-held');
        told();
    }
    function show(menu, row) {
        for (const other of rowsOf(menu)) other.toggleAttribute('data-active', other === row);
    }
    // The box a slide points at, as aim() there: over the neck it is the lowest one
    // already, and back on the button or well past the boxes it is none. This goes
    // by their layout, as they may still be springing out.
    function aim(menu, x, y) {
        const boxes = menu.querySelector('.hold-boxes'), card = menu.querySelector('.hold-card');
        const origin = menu.getBoundingClientRect(), rows = rowsOf(menu);
        const left = origin.left + boxes.offsetLeft, top = origin.top + boxes.offsetTop;
        const beside = measure('beside');
        if (y >= top + boxes.offsetHeight || y < top - measure('above')) return null;
        if (x < left - beside || x > left + boxes.offsetWidth + beside) return null;
        const index = Math.floor((top + card.offsetHeight - y) / (card.offsetHeight / rows.length));
        return rows[Math.min(Math.max(index, 0), rows.length - 1)];
    }

    const holds = target => target.closest?.('[data-hold]');
    listen('pointerdown', e => {
        // A second finger calls it off.
        if (press && !e.isPrimary) { taken = true; return close(); }
        if (e.isPrimary) taken = false;
        const button = holds(e.target);
        if (!button || button.disabled || !e.isPrimary || e.button !== 0) return;
        const menu = document.getElementById(button.dataset.hold);
        if (!menu) return;
        drop();
        unshade();
        // Pressing the button of open boxes slides again, or puts them away.
        const again = opened() === menu;
        press = {menu, button, id: e.pointerId, x: e.clientX, y: e.clientY,
            again, opened: again, slid: false, row: null, timer: 0};
        if (!again) {
            const pressed = press;
            // Only shown where there are no animations, and so no shadow.
            button.setAttribute('data-pressed', '');
            menu.setAttribute('data-pressing', '');
            press.timer = setTimeout(() => { pressed.opened = true; open(menu); }, measure('time', menu));
        }
        try { button.setPointerCapture(e.pointerId); } catch { /* The pointer is already gone. */ }
    });
    listen('pointermove', e => {
        if (press?.id !== e.pointerId) return;
        const across = Math.abs(e.clientX - press.x), up = press.y - e.clientY;
        const slides = Math.hypot(across, up) > measure('slide');
        if (!press.opened) {
            if (!slides) return;
            // Sideways or down it is neither a hold nor on its way to the boxes.
            if (up <= across) return drop();
            clearTimeout(press.timer);
            press.opened = true;
            open(press.menu);
        }
        press.slid ||= slides;
        const row = press.slid ? aim(press.menu, e.clientX, e.clientY) : null;
        if (row && row !== press.row) window.__motion?.picture(row);
        press.row = row;
        show(press.menu, row);
    });
    listen('pointerup', e => {
        if (press?.id !== e.pointerId) return;
        const {menu, button, opened, again, slid, row} = press;
        taken = opened;
        drop();
        if (!opened) shade({menu, button});
        if (row?.isConnected && !row.disabled) row.click();
        else if (slid || again) close();
    });
    listen('pointercancel', e => {
        if (press?.id !== e.pointerId) return;
        taken = true;
        if (press.opened) close();
        else drop();
    });
    // As in quick_menu.js: taking the touch keeps Android from answering a hold with
    // a buzz of its own, and so what a tap does is done here.
    listen('touchstart', e => { if (holds(e.target)) e.preventDefault(); }, {passive: false});
    listen('touchend', e => {
        const button = holds(e.target), touch = e.changedTouches[0];
        if (!button || taken || !button.contains(document.elementFromPoint(touch.clientX, touch.clientY))) return;
        document.activeElement?.blur();
        button.click();
    });
    // What a mouse makes of letting go after a hold.
    listen('click', e => {
        if (!taken || !e.detail || !holds(e.target)) return;
        taken = false;
        e.preventDefault();
        e.stopImmediatePropagation();
    }, {capture: true});
    listen('click', e => { if (e.target.closest?.('.hold-row, .hold-shade')) close(); });
    listen('contextmenu', e => {
        if (e.target.closest?.('.hold-menu')) return e.preventDefault();
        const button = holds(e.target);
        if (!button) return;
        e.preventDefault();
        const menu = document.getElementById(button.dataset.hold);
        if (press || !menu || button.disabled || opened() === menu) return;
        open(menu);
        // The menu key has no button of its own.
        if (e.button !== 2) focus(menu, 0);
    });
    // To the next box that does something from the one at `index`, going up or down.
    function focus(menu, index, step = 1) {
        const rows = rowsOf(menu);
        while (rows[index]?.disabled) index += step;
        rows[index]?.focus({preventScroll: true});
    }
    listen('keydown', e => {
        const menu = opened();
        if (!menu) return;
        const step = {ArrowUp: 1, ArrowDown: -1}[e.key];
        if (step) {
            e.preventDefault();
            const at = rowsOf(menu).indexOf(document.activeElement);
            focus(menu, at < 0 ? 0 : at + step, step);
        } else if (e.key === 'Escape') {
            close();
            buttonOf(menu)?.focus({preventScroll: true});
        }
    });
    window.addEventListener('blur', close, {signal});
    signal.addEventListener('abort', close);
    window.__holdMenu = {close};
})();
