// The Fitness Tracker's map: squares from `/fitness-tiles/…`, which the app
// answers, a route over them, and marks along it. `map.rs` makes one and tells
// it things through `window.__fitnessMaps`.
(() => {
    if (window.__fitnessMaps) return;

    const SQUARE = 256;
    const CLOSEST = 20;
    const maps = new Map();
    // What was told to a map before it was made.
    const early = new Map();
    const reduced = matchMedia('(prefers-reduced-motion: reduce)');
    const project = (lat, lon) => {
        const sin = Math.sin(Math.max(-85.05, Math.min(85.05, lat)) * Math.PI / 180);
        return [lon / 360 + 0.5, 0.5 - Math.log((1 + sin) / (1 - sin)) / (4 * Math.PI)];
    };
    const latitude = y => Math.atan(Math.sinh(Math.PI * (1 - 2 * y))) * 180 / Math.PI;

    // Whether the page behind the map is dark, whatever way its theme is chosen.
    const shades = new Map();
    function isDark(element) {
        const color = getComputedStyle(element).backgroundColor;
        if (!shades.has(color)) {
            const canvas = document.createElement('canvas');
            canvas.width = canvas.height = 1;
            const context = canvas.getContext('2d');
            context.fillStyle = color;
            context.fillRect(0, 0, 1, 1);
            const [red, green, blue] = context.getImageData(0, 0, 1, 1).data;
            shades.set(color, red * 0.3 + green * 0.59 + blue * 0.11 < 110);
        }
        return shades.get(color);
    }

    // The squares outlive the maps, so that going back to one is instant.
    const squares = new Map();
    // Mapbox's have sixteen times the pixels, so fewer of them are kept.
    const most = key => key.startsWith('mapbox/') ? 64 : 260;
    let loading = 0;
    const waiting = [];

    function square(key) {
        let found = squares.get(key);
        if (found) {
            // The ones used longest ago go first.
            squares.delete(key);
            squares.set(key, found);
            return found;
        }
        found = { image: null, failed: false, at: performance.now() };
        squares.set(key, found);
        waiting.push(key);
        while (squares.size > most(key)) {
            const [old, value] = squares.entries().next().value;
            value.image?.close?.();
            squares.delete(old);
        }
        next();
        return found;
    }

    // Squares that the app is still getting. It answers "not yet" and tells when one
    // has come, as nothing else gets through on a phone while a request is waiting.
    const coming = new Map();
    const come = new Set();
    // Counts how often the page was closed.
    let closed = 0;

    function arrival(key) {
        if (come.delete(key)) return true;
        return new Promise(done => {
            const late = setTimeout(() => tell(false), 60000);
            const tell = there => {
                clearTimeout(late);
                coming.delete(key);
                done(there);
            };
            coming.set(key, tell);
        });
    }

    async function next() {
        if (loading >= 6 || !waiting.length) return;
        // The latest asked for is the one being looked at.
        const key = waiting.pop();
        const entry = squares.get(key);
        if (!entry) return next();
        loading += 1;
        try {
            const ask = () => fetch(`/fitness-tiles/${key}`, { cache: 'no-store' });
            const page = closed;
            let answer = await ask();
            while (answer.status === 202 && page === closed && await arrival(key)) answer = await ask();
            if (answer.status !== 200) throw new Error(answer.status);
            const image = await createImageBitmap(await answer.blob());
            // It may have made room for others meanwhile.
            if (squares.get(key) === entry) entry.image = image;
            else image.close();
        } catch {
            entry.failed = performance.now();
        }
        loading -= 1;
        for (const map of maps.values()) map.dirty();
        next();
    }

    class Route {
        constructor(element, set) {
            this.element = element;
            this.ground = element.querySelector('.fit-map-ground');
            this.lines = element.querySelector('.fit-map-lines');
            this.zoom = 15;
            this.x = 0.5;
            this.y = 0.5;
            this.placed = false;
            this.style = 'standard';
            this.closest = 19;
            this.square = SQUARE;
            this.points = [];
            this.joined = [];
            this.colors = null;
            this.color = '#c43d1b';
            this.marks = [];
            this.position = null;
            this.follow = false;
            this.fitted = false;
            this.inset = 32;
            this.touches = new Map();
            this.control = new AbortController();
            this.frame = 0;
            const listen = (name, handler, passive = true) =>
                this.lines.addEventListener(name, handler.bind(this), { signal: this.control.signal, passive });
            listen('pointerdown', this.down);
            listen('pointermove', this.moved);
            listen('pointerup', this.up);
            listen('pointercancel', this.up);
            listen('wheel', this.wheel, false);
            listen('keydown', this.key, false);
            this.sizes = new ResizeObserver(() => {
                const was = [this.width, this.height];
                this.width = element.clientWidth;
                this.height = element.clientHeight;
                if (this.fitted && (was[0] !== this.width || was[1] !== this.height)) this.fit();
                this.dirty();
            });
            this.width = element.clientWidth;
            this.height = element.clientHeight;
            this.sizes.observe(element);
            this.set(set);
        }

        set({ style, closest, square, dark, route, more, colors, color, marks, position, follow, fit, still, directions }) {
            if (directions !== undefined) this.directions = directions;
            if (style !== undefined) {
                this.style = style;
                this.closest = closest;
                this.square = square ?? SQUARE;
            }
            if (dark !== undefined) this.dark = dark;
            if (route) {
                this.points = [];
                this.joined = [];
                this.add(route);
            }
            if (more) this.add(more);
            if (colors !== undefined) this.colors = colors;
            if (color !== undefined) this.color = color;
            if (marks) this.marks = marks.map(mark => ({ ...mark, at: project(mark.lat, mark.lon) }));
            if (position !== undefined) {
                this.position = position && { ...position, at: project(position.lat, position.lon) };
            }
            if (still !== undefined) this.element.dataset.still = still;
            if (follow !== undefined) this.follow = follow;
            if (this.follow && this.position) {
                [this.x, this.y] = this.position.at;
                this.placed = true;
            }
            if (fit) this.fit();
            this.element.dataset.following = this.follow;
            this.dirty();
        }

        add(points) {
            for (const [lat, lon, joined] of points) {
                this.points.push(project(lat, lon));
                this.joined.push(joined);
            }
        }

        // Shows the whole route.
        fit() {
            const all = this.points.length ? this.points : this.marks.map(mark => mark.at);
            if (!all.length || !this.width) {
                this.fitted = true;
                return;
            }
            let [left, top] = all[0], [right, bottom] = all[0];
            for (const [x, y] of all) {
                left = Math.min(left, x);
                right = Math.max(right, x);
                top = Math.min(top, y);
                bottom = Math.max(bottom, y);
            }
            const room = (size, inset) => Math.max(size - 2 * inset, 40) / SQUARE;
            const zoom = Math.log2(Math.min(
                room(this.width, this.inset) / Math.max(right - left, 1e-9),
                room(this.height, this.inset) / Math.max(bottom - top, 1e-9),
            ));
            this.zoom = Math.max(1, Math.min(zoom, 17));
            this.x = (left + right) / 2;
            this.y = (top + bottom) / 2;
            this.fitted = true;
            this.placed = true;
            this.dirty();
        }

        limit() {
            this.zoom = Math.max(1, Math.min(this.zoom, CLOSEST));
            this.x -= Math.floor(this.x);
            this.y = Math.max(0, Math.min(1, this.y));
        }

        // Zooms so that what is under (px, py) stays there.
        zoomAt(by, px, py) {
            const before = SQUARE * 2 ** this.zoom;
            const x = this.x + (px - this.width / 2) / before;
            const y = this.y + (py - this.height / 2) / before;
            this.zoom = Math.max(1, Math.min(this.zoom + by, CLOSEST));
            const after = SQUARE * 2 ** this.zoom;
            if (!this.follow) {
                this.x = x - (px - this.width / 2) / after;
                this.y = y - (py - this.height / 2) / after;
            }
            this.fitted = false;
            this.limit();
            this.dirty();
        }

        // The same in a quick movement, for a button.
        zoomBy(by, px = this.width / 2, py = this.height / 2) {
            cancelAnimationFrame(this.gliding);
            if (reduced.matches) return this.zoomAt(by, px, py);
            const start = performance.now();
            let done = 0;
            const step = now => {
                const t = Math.min((now - start) / 180, 1);
                const to = by * (1 - (1 - t) ** 3);
                this.zoomAt(to - done, px, py);
                done = to;
                if (t < 1) this.gliding = requestAnimationFrame(step);
            };
            this.gliding = requestAnimationFrame(step);
        }

        shift(dx, dy) {
            const scale = SQUARE * 2 ** this.zoom;
            this.x -= dx / scale;
            this.y -= dy / scale;
            this.follow = false;
            this.fitted = false;
            this.element.dataset.following = false;
            this.limit();
            this.dirty();
        }

        place(event) {
            const box = this.lines.getBoundingClientRect();
            return [event.clientX - box.left, event.clientY - box.top];
        }

        down(event) {
            if (this.element.dataset.still === 'true') return;
            cancelAnimationFrame(this.gliding);
            this.lines.setPointerCapture(event.pointerId);
            this.touches.set(event.pointerId, this.place(event));
            this.speed = [0, 0];
            this.pressed = { at: performance.now(), place: this.place(event), moved: false };
        }

        moved(event) {
            const was = this.touches.get(event.pointerId);
            if (!was) return;
            const now = this.place(event);
            const dx = now[0] - was[0], dy = now[1] - was[1];
            if (this.touches.size === 1) {
                if (!this.pressed.moved
                    && Math.hypot(now[0] - this.pressed.place[0], now[1] - this.pressed.place[1]) < 6) return;
                this.pressed.moved = true;
                this.shift(dx, dy);
                this.speed = [this.speed[0] * 0.6 + dx * 0.4, this.speed[1] * 0.6 + dy * 0.4];
                this.last = performance.now();
            } else {
                const other = [...this.touches].find(([id]) => id !== event.pointerId)?.[1];
                if (!other) return;
                this.pressed.moved = true;
                const before = Math.hypot(was[0] - other[0], was[1] - other[1]);
                const after = Math.hypot(now[0] - other[0], now[1] - other[1]);
                if (before > 8 && after > 8) {
                    this.zoomAt(Math.log2(after / before), (now[0] + other[0]) / 2, (now[1] + other[1]) / 2);
                }
                if (!this.follow) this.shift(dx / 2, dy / 2);
            }
            this.touches.set(event.pointerId, now);
        }

        up(event) {
            if (!this.touches.delete(event.pointerId) || this.touches.size) return;
            const now = performance.now();
            if (!this.pressed.moved && event.type === 'pointerup') {
                const place = this.pressed.place;
                const again = this.tapped && now - this.tapped.at < 320
                    && Math.hypot(place[0] - this.tapped.place[0], place[1] - this.tapped.place[1]) < 40;
                this.tapped = again ? null : { at: now, place };
                if (again) this.zoomBy(1, ...place);
                return;
            }
            if (now - this.last > 60 || reduced.matches) return;
            // It slides on a little, as something pushed would.
            let [vx, vy] = this.speed;
            const glide = () => {
                vx *= 0.92;
                vy *= 0.92;
                if (Math.hypot(vx, vy) < 0.4) return;
                this.shift(vx, vy);
                this.gliding = requestAnimationFrame(glide);
            };
            this.gliding = requestAnimationFrame(glide);
        }

        wheel(event) {
            if (this.element.dataset.still === 'true') return;
            event.preventDefault();
            this.zoomAt(-event.deltaY / 300, ...this.place(event));
        }

        key(event) {
            const step = { ArrowLeft: [60, 0], ArrowRight: [-60, 0], ArrowUp: [0, 60], ArrowDown: [0, -60] }[event.key];
            if (step) this.shift(...step);
            else if (event.key === '+' || event.key === '=') this.zoomBy(1);
            else if (event.key === '-') this.zoomBy(-1);
            else return;
            event.preventDefault();
        }

        dirty() {
            if (!this.frame) {
                this.frame = requestAnimationFrame(() => {
                    this.frame = 0;
                    this.draw();
                });
            }
        }

        canvas(canvas, ratio) {
            const width = Math.round(this.width * ratio), height = Math.round(this.height * ratio);
            if (canvas.width !== width || canvas.height !== height) {
                canvas.width = width;
                canvas.height = height;
            }
            const context = canvas.getContext('2d');
            context.setTransform(ratio, 0, 0, ratio, 0, 0);
            context.clearRect(0, 0, this.width, this.height);
            return context;
        }

        draw() {
            if (!this.element.isConnected) return;
            if (!this.width || !this.height) return;
            const ratio = Math.min(devicePixelRatio || 1, 3);
            this.drawGround(this.canvas(this.ground, ratio), ratio);
            this.drawLines(this.canvas(this.lines, ratio), 1);
        }

        drawGround(context, ratio) {
            this.element.dataset.dark = this.dark === 'auto' ? isDark(this.element) : this.dark;
            if (this.style === 'blank' || !this.placed) return true;
            // On a fine screen, closer squares make up for how small it is. Those that
            // are meant to be wider are fine already, and are from further out.
            const wider = Math.log2(this.square / SQUARE);
            const finer = !wider && ratio > 1.5 ? 0.5 : 0;
            const zoom = Math.max(0, Math.min(Math.round(this.zoom - wider + finer), this.closest));
            const size = SQUARE * 2 ** (this.zoom - zoom);
            const count = 2 ** zoom;
            const left = this.x * count * size - this.width / 2;
            const top = this.y * count * size - this.height / 2;
            let whole = true;
            context.imageSmoothingQuality = 'high';
            for (let row = Math.floor(top / size); row * size < top + this.height; row += 1) {
                if (row < 0 || row >= count) continue;
                for (let column = Math.floor(left / size); column * size < left + this.width; column += 1) {
                    const x = ((column % count) + count) % count;
                    const px = column * size - left, py = row * size - top;
                    const found = square(`${this.style}/${zoom}/${x}/${row}`);
                    if (found.failed && performance.now() - found.failed > 15000) {
                        squares.delete(`${this.style}/${zoom}/${x}/${row}`);
                    }
                    if (found.image) {
                        // A hair wider, so that no seams show between them.
                        context.drawImage(found.image, px, py, size + 0.5, size + 0.5);
                        continue;
                    }
                    if (!found.failed) whole = false;
                    // Until it is there, a part of a wider one.
                    for (let up = 1; up <= 5 && zoom - up >= 0; up += 1) {
                        const part = 2 ** up;
                        const wide = squares.get(`${this.style}/${zoom - up}/${Math.floor(x / part)}/${Math.floor(row / part)}`);
                        if (!wide?.image) continue;
                        const share = wide.image.width / part;
                        context.drawImage(
                            wide.image, (x % part) * share, (row % part) * share, share, share,
                            px, py, size + 0.5, size + 0.5,
                        );
                        break;
                    }
                }
            }
            return whole;
        }

        at([x, y]) {
            const scale = SQUARE * 2 ** this.zoom;
            return [(x - this.x) * scale + this.width / 2, (y - this.y) * scale + this.height / 2];
        }

        drawLines(context, thick) {
            const places = this.points.map(point => this.at(point));
            context.lineJoin = 'round';
            context.lineCap = 'round';
            const line = (from, to) => {
                context.beginPath();
                let last = null;
                for (let index = from; index < to; index += 1) {
                    const place = places[index];
                    if (last === null || !this.joined[index]) {
                        context.moveTo(...place);
                    } else if (Math.abs(place[0] - last[0]) + Math.abs(place[1] - last[1]) < 1.5 && index < to - 1) {
                        // Too close to see.
                        continue;
                    } else {
                        context.lineTo(...place);
                    }
                    last = place;
                }
                context.stroke();
            };
            // Some colors a number has are as light as the map under them.
            const light = this.colors && this.element.dataset.dark !== 'true';
            context.strokeStyle = light ? 'rgba(45, 40, 50, 0.85)' : 'rgba(255, 255, 255, 0.9)';
            context.lineWidth = (light ? 7 : 8) * thick;
            line(0, places.length);
            context.lineWidth = 5 * thick;
            if (this.colors) {
                // Runs of one color are one line; each begins where the last ended.
                let from = 0;
                for (let index = 1; index <= places.length; index += 1) {
                    if (index < places.length && this.colors[index] === this.colors[from + 1]) continue;
                    context.strokeStyle = `#${(this.colors[Math.min(from + 1, places.length - 1)] ?? 0).toString(16).padStart(6, '0')}`;
                    line(from, index);
                    from = index - 1;
                    if (index === places.length) break;
                }
            } else {
                context.strokeStyle = this.color;
                line(0, places.length);
            }
            // What the way does not join is where it was paused.
            context.setLineDash([2, 9 * thick]);
            context.lineWidth = 3 * thick;
            context.strokeStyle = 'rgba(90, 90, 90, 0.8)';
            for (let index = 1; index < places.length; index += 1) {
                if (this.joined[index]) continue;
                context.beginPath();
                context.moveTo(...places[index - 1]);
                context.lineTo(...places[index]);
                context.stroke();
            }
            context.setLineDash([]);
            if (this.directions) this.drawDirections(context, places, thick);
            for (const mark of this.marks) this.drawMark(context, mark, thick);
            if (this.position) {
                const [x, y] = this.at(this.position.at);
                const around = this.position.accuracy;
                if (around) {
                    const meters = 40075016.7 * Math.cos(this.position.lat * Math.PI / 180);
                    context.beginPath();
                    context.arc(x, y, Math.max(around / meters * SQUARE * 2 ** this.zoom, 9), 0, 7);
                    context.fillStyle = 'rgba(33, 118, 255, 0.16)';
                    context.fill();
                }
                context.beginPath();
                context.arc(x, y, 8, 0, 7);
                context.fillStyle = '#2176ff';
                context.fill();
                context.lineWidth = 3;
                context.strokeStyle = '#fff';
                context.stroke();
            }
        }

        // Small chevrons follow the traveled segments, never the dotted gaps.
        drawDirections(context, places, thick) {
            const gap = 60 * thick;
            let next = gap / 2;
            context.beginPath();
            for (let index = 1; index < places.length; index++) {
                if (!this.joined[index]) { next = gap / 2; continue; }
                const [x, y] = places[index - 1];
                const [endX, endY] = places[index];
                const length = Math.hypot(endX - x, endY - y);
                if (next <= length && length > 0) {
                    const ux = (endX - x) / length, uy = (endY - y) / length;
                    // One is enough on a long segment, even at close zoom.
                    const along = length > 2 * gap ? length / 2 : next;
                    const mx = x + ux * along, my = y + uy * along;
                    const d = 2 * thick;
                    context.moveTo(mx - (ux + uy) * d, my + (ux - uy) * d);
                    context.lineTo(mx + ux * d, my + uy * d);
                    context.lineTo(mx - (ux - uy) * d, my - (ux + uy) * d);
                }
                next -= length;
                if (next <= 0) next = (next % gap + gap) || gap;
            }
            context.lineWidth = 1.25 * thick;
            context.strokeStyle = 'rgba(255, 255, 255, 0.9)';
            context.stroke();
        }

        // The start is a green ring, the end a filled red dot, and the rest
        // have names.
        drawMark(context, mark, thick) {
            const [x, y] = this.at(mark.at);
            context.beginPath();
            context.arc(x, y, (mark.kind === 'here' ? 9 : 7) * thick, 0, 7);
            context.fillStyle = { start: '#fff', end: '#d3302f', here: this.color, named: '#fff' }[mark.kind];
            context.fill();
            context.lineWidth = 3 * thick;
            context.strokeStyle = { start: '#1f8a3b', named: '#222' }[mark.kind] ?? '#fff';
            context.stroke();
            if (!mark.name) return;
            context.font = '600 12px system-ui, sans-serif';
            const wide = context.measureText(mark.name).width + 12;
            context.fillStyle = 'rgba(255, 255, 255, 0.92)';
            context.beginPath();
            context.roundRect(x - wide / 2, y - 32, wide, 20, 6);
            context.fill();
            context.fillStyle = '#222';
            context.textAlign = 'center';
            context.fillText(mark.name, x, y - 18);
            context.textAlign = 'start';
        }

        // Waits until every square is there, for a picture of it.
        async whole() {
            for (let tries = 0; tries < 60; tries += 1) {
                const ratio = Math.min(devicePixelRatio || 1, 3);
                if (this.drawGround(this.canvas(this.ground, ratio), ratio)) break;
                await new Promise(done => setTimeout(done, 150));
            }
        }

        close() {
            this.control.abort();
            this.sizes.disconnect();
            cancelAnimationFrame(this.frame);
            cancelAnimationFrame(this.gliding);
        }
    }

    function volume() {
        // The volume buttons go to the map made last (`Screen.kt`).
        window.__fitnessMap = [...maps.values()].at(-1);
    }

    window.__fitnessMaps = {
        make(id, set) {
            const element = document.getElementById(id);
            if (!element) return;
            maps.get(id)?.close();
            maps.delete(id);
            const map = new Route(element, set);
            maps.set(id, map);
            for (const more of early.get(id) ?? []) map.set(more);
            early.delete(id);
            volume();
        },
        set(id, set) {
            const map = maps.get(id);
            if (map) map.set(set);
            else early.set(id, [...early.get(id) ?? [], set]);
        },
        // These squares have come, and can be asked for again.
        come(keys) {
            for (const key of keys) {
                if (coming.has(key)) coming.get(key)(true);
                else come.add(key);
            }
        },
        // The page is closed, so what has not come yet is asked for anew next time.
        stop() {
            closed += 1;
            for (const key of [...waiting.splice(0), ...coming.keys()]) squares.delete(key);
            for (const tell of [...coming.values()]) tell(false);
            come.clear();
        },
        get(id) {
            return maps.get(id);
        },
        zoomBy(id, by) {
            maps.get(id)?.zoomBy(by);
        },
        // Where the middle of the map is, for tests and for whoever asks.
        center(id) {
            const map = maps.get(id);
            return map && { lat: latitude(map.y), lon: map.x * 360 - 180, zoom: map.zoom };
        },
        close(id) {
            maps.get(id)?.close();
            maps.delete(id);
            early.delete(id);
            volume();
        },
    };
    for (const [id, set] of window.__fitnessEarly ?? []) window.__fitnessMaps.set(id, set);
    window.__fitnessEarly = [];
})();
