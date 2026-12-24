// Leaving a page drops its timeline, so remember where each one was scrolled
// and put its replacement back there. `pane` is `day` for the Agenda's timeline
// and `plan` for the planner's.
window.__timelineScroll ??= (() => {
    const panes = {day: '#calendar-pane .timeline-scroll', plan: '.mobile-planner .timeline-scroll'};
    // How far down each pane was, as a share of its timeline's height, which
    // survives a zoom made on another page.
    const left = {};
    // Timelines already put somewhere, which a refresh must not move.
    const placed = new WeakSet();
    const live = pane => [...document.querySelectorAll(panes[pane])]
        .find(scroller => !scroller.closest('[data-swipe-preview]'));
    const frame = () => new Promise(resolve => requestAnimationFrame(resolve));
    const save = (pane, scroller) => { left[pane] = scroller.scrollTop / scroller.scrollHeight; };
    document.addEventListener('scroll', event => {
        for (const pane in left) {
            if (event.target !== live(pane)) continue;
            placed.add(event.target);
            save(pane, event.target);
        }
    }, {capture: true, passive: true});
    return {
        // Return to where the pane was left if `recall` is set, and otherwise
        // put the current time in the middle.
        async place(pane, recall) {
            recall &&= pane in left;
            // A returning timeline is placed as soon as it exists, before it
            // is seen at the top. Another day's is not drawn until next frame.
            let scroller = recall && live(pane);
            for (let tries = 0; !scroller && tries < 10; tries++) {
                await frame();
                scroller = live(pane);
            }
            if (!scroller?.clientHeight) return false;
            if (recall) {
                if (!placed.has(scroller)) scroller.scrollTop = left[pane] * scroller.scrollHeight;
            } else {
                const anchor = scroller.querySelector('.alarm-needle') || scroller.querySelector('#now-line') || scroller.querySelector('#timeline-anchor');
                if (!anchor) return false;
                scroller.scrollTop += anchor.getBoundingClientRect().top
                    - scroller.getBoundingClientRect().top - scroller.clientHeight / 2;
                save(pane, scroller);
            }
            placed.add(scroller);
            return true;
        },
    };
})();
