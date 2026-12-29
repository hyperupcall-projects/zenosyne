// How the phone moves: controls that give and spring back, pictures in the
// navigation that play when pressed, and leaves that fly to the Life tree.
// What each moment looks like comes with it from `motion.rs`, out of the same
// numbers the desktop draws from.
(() => {
    const TIMES = __TIMES__;
    const CONTROL = 'button, [role="button"], select, summary, .checkbox-line, .grid-event, .all-day-chip';
    // What squashes when something on it is ticked, dropped or started.
    const ROW = '.tasks-row, .task-card, .grid-event, .all-day-chip, .focus-card, .habit-row,'
        + ' .plan-card, .task-row, .agenda-row, .clock-dial, button';

    window.__motion?.stop();
    const control = new AbortController();
    const listen = (name, handler) =>
        document.addEventListener(name, handler, { signal: control.signal, capture: true, passive: true });

    const reduced = matchMedia('(prefers-reduced-motion: reduce)');
    let on = true;
    let press = null;
    let last = null;
    let layer = null;
    const still = () => !on || reduced.matches;

    // ------------------------------------------------------------- presses

    // A wide row gives by no more than a few pixels, as a button does.
    const most = width => 2 * TIMES.pressInset / Math.max(width, 1);
    const give = width => Math.max(TIMES.pressScale, 1 - most(width));
    // What is that wide has something right beside it. Only what stands off the
    // page may come out past its own size, over that; the rest settles into it.
    const wide = width => 1 - most(width) > TIMES.pressScale;
    const flat = element => getComputedStyle(element).boxShadow === 'none';

    function pressed(event) {
        const target = event.target;
        if (!(target instanceof Element)) return;
        last = { x: event.clientX, y: event.clientY, target, at: performance.now() };
        released();
        const found = target.closest(CONTROL);
        if (still() || !found || found.disabled || !event.isPrimary) return;
        const to = give(found.offsetWidth || found.getBoundingClientRect().width);
        press = {
            element: found, x: event.clientX, y: event.clientY,
            animation: found.animate({ scale: [1, to] }, { duration: 80, easing: 'ease-out', fill: 'forwards' }),
        };
    }

    function released() {
        if (!press) return;
        const { element, animation } = press;
        press = null;
        const from = getComputedStyle(element).scale;
        animation.cancel();
        if (!element.isConnected || from === 'none') return;
        const settles = wide(element.offsetWidth) && flat(element);
        element.animate({ scale: [from, 1] }, {
            duration: TIMES.press, easing: settles ? TIMES.easeOut : TIMES.spring,
        });
    }

    // A scroll or a drag is not a press.
    function moved(event) {
        if (press && Math.hypot(event.clientX - press.x, event.clientY - press.y) > 10) released();
    }

    listen('pointerdown', pressed);
    listen('pointermove', moved);
    listen('pointerup', released);
    listen('pointercancel', released);

    // --------------------------------------------------------- navigation

    function played(event) {
        picture(event.target instanceof Element && event.target.closest('button'));
    }

    // Plays the picture on a button.
    function picture(button) {
        // The button keeps the mark, not the picture: a press can swap the picture.
        if (!button || still() || !button.querySelector('[class*="mv-"]')) return;
        clearTimeout(button.__playing);
        button.removeAttribute('data-playing');
        button.getBoundingClientRect();
        button.setAttribute('data-playing', '');
        button.__playing = setTimeout(() => button.removeAttribute('data-playing'), TIMES.icon + 60);
    }
    listen('click', played);

    // Slides the page on show in from `side`: 1 from the right, -1 from the left.
    function slide(side) {
        if (still()) return;
        requestAnimationFrame(() => {
            for (const element of document.querySelector('.app')?.children ?? []) {
                if (element.matches('.nav-card, .panel-footer, .quick-menu, .hold-menu, .alarm-ringing-banner')) continue;
                if (getComputedStyle(element).position === 'fixed') continue;
                element.animate(
                    { translate: [`${side * TIMES.pageSlide}px`, '0px'], opacity: [1 - TIMES.pageFade, 1] },
                    { duration: TIMES.page, easing: TIMES.easeOut },
                );
            }
        });
    }

    // ------------------------------------------------------------- moments

    function squash([x, y], length, on, tries = 10) {
        const recent = last && performance.now() - last.at <= 1500 && last.target.isConnected;
        const row = on ? document.querySelector(on) : recent && last.target.closest(ROW);
        // What was just added is on the page a moment later.
        if (!row && on && tries) requestAnimationFrame(() => squash([x, y], length, on, tries - 1));
        if (!row) return;
        const box = row.getBoundingClientRect();
        // As with a press, a wide row does not grow out over its neighbours.
        const within = wide(box.width) && flat(row);
        const share = (frames, size) => {
            const furthest = Math.max(...frames.map(frame => Math.abs(frame - 1)));
            return frames.map(frame => {
                const scale = 1 + (frame - 1) * Math.min(1, most(size) / furthest);
                return within ? Math.min(scale, 1) : scale;
            });
        };
        const across = share(x, box.width);
        const down = share(y, box.height);
        row.animate(
            across.map((value, index) => ({ scale: `${value} ${down[index]}`, offset: TIMES.squash[index] })),
            { duration: length, easing: 'ease-in-out' },
        );
    }

    function fly({ steps, delay, length, size, color }, from, to) {
        const width = innerWidth, height = innerHeight;
        const leaf = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
        leaf.setAttribute('viewBox', '-0.5 -0.5 1 1');
        leaf.setAttribute('width', size);
        leaf.setAttribute('height', size);
        leaf.style.cssText = `position:absolute;left:${-size / 2}px;top:${-size / 2}px;opacity:0;will-change:transform`;
        const path = document.createElementNS('http://www.w3.org/2000/svg', 'path');
        path.setAttribute('d', TIMES.leaf);
        path.style.fill = color;
        leaf.append(path);
        layer.append(leaf);
        const frames = steps.map(([fx, tx, wx, x, fy, ty, wy, y, angle, scale, alpha]) => ({
            transform: `translate(${from.x * fx + to.x * tx + width * wx + x}px, ${from.y * fy + to.y * ty + height * wy + y}px)`
                + ` rotate(${angle}rad) scale(${scale})`,
            opacity: alpha,
        }));
        leaf.animate(frames, { delay, duration: length }).finished
            .catch(() => {})
            .then(() => leaf.remove());
    }

    function leaves(group, landings) {
        if (!group.length) return;
        if (!layer?.isConnected) {
            layer = document.createElement('div');
            layer.setAttribute('aria-hidden', 'true');
            layer.style.cssText = 'position:fixed;inset:0;overflow:hidden;pointer-events:none;z-index:2147483000';
            document.body.append(layer);
        }
        const tree = document.querySelector('.nav-life');
        const box = tree?.getBoundingClientRect();
        const recent = last && performance.now() - last.at < 4000;
        const from = recent ? last : { x: innerWidth / 2, y: innerHeight * 0.7 };
        const to = box ? { x: box.x + box.width / 2, y: box.y + box.height / 2 } : { x: innerWidth, y: 0 };
        for (const leaf of group) fly(leaf, from, to);
        for (const delay of landings) {
            tree?.querySelector('svg')?.animate(
                { scale: [1, 1.2, 0.96, 1], offset: [0, 0.4, 0.75, 1] },
                { delay, duration: TIMES.land, easing: 'ease-in-out' },
            );
        }
    }

    // -------------------------------------------------------------- sounds

    // Its own output, so nothing here can cut off an alarm. It sleeps when
    // there is nothing to play.
    let audio = null;
    let quiet = 0;
    const sounds = new Map();

    async function sound(name, wav) {
        audio ??= new AudioContext();
        if (wav) {
            const bytes = Uint8Array.from(atob(wav), letter => letter.charCodeAt(0));
            sounds.set(name, audio.decodeAudioData(bytes.buffer));
        }
        const buffer = await sounds.get(name);
        if (!buffer) return;
        clearTimeout(quiet);
        await audio.resume();
        const source = audio.createBufferSource();
        source.buffer = buffer;
        source.connect(audio.destination);
        source.start();
        quiet = setTimeout(() => audio.suspend(), buffer.duration * 1000 + 1500);
    }

    window.__motion = {
        set(value) {
            on = value;
            document.documentElement.dataset.motion = value ? 'on' : 'off';
        },
        play(moment) {
            if (still()) return;
            squash(moment.squash, moment.length, moment.on);
            leaves(moment.leaves, moment.landings);
        },
        slide,
        picture,
        sound: (name, wav) => { sound(name, wav).catch(error => console.warn('sound', name, error)); },
        stop() {
            control.abort();
            layer?.remove();
            audio?.close();
        },
    };
})();
