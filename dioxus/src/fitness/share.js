// Makes the picture a workout is shared with: its map, darkened towards the
// bottom, with a few numbers over it. `share.rs` runs this with what to write.
const SHARED = __SHARED__;
const map = window.__fitnessMaps?.get(SHARED.map);
if (!map) {
    dioxus.send({ error: 'The map is not there yet.' });
} else {
    try {
        dioxus.send({ picture: await picture(map) });
    } catch (error) {
        dioxus.send({ error: String(error?.message ?? error) });
    }
}

async function picture(map) {
    const width = SHARED.width;
    const ratio = width / map.width;
    const height = Math.round(map.height * ratio);
    const canvas = document.createElement('canvas');
    canvas.width = width;
    canvas.height = height;
    const context = canvas.getContext('2d');
    await map.whole();

    // The squares go through a canvas of their own, so that they can be
    // turned dark without the route.
    const layer = document.createElement('canvas');
    layer.width = width;
    layer.height = height;
    const ground = layer.getContext('2d', { willReadFrequently: true });
    ground.fillStyle = '#e8e8e8';
    ground.fillRect(0, 0, width, height);
    ground.setTransform(ratio, 0, 0, ratio, 0, 0);
    map.drawGround(ground, ratio);
    ground.setTransform(1, 0, 0, 1, 0, 0);
    if (map.element.dataset.dark === 'true') darken(ground, width, height);
    context.drawImage(layer, 0, 0);
    context.setTransform(ratio, 0, 0, ratio, 0, 0);
    map.drawLines(context, 1);
    context.setTransform(1, 0, 0, 1, 0, 0);

    const shade = context.createLinearGradient(0, height * 0.5, 0, height);
    shade.addColorStop(0, 'rgba(3, 3, 27, 0)');
    shade.addColorStop(1, 'rgba(3, 3, 27, 0.88)');
    context.fillStyle = shade;
    context.fillRect(0, height * 0.5, width, height * 0.5);
    const lid = context.createLinearGradient(0, 0, 0, height * 0.2);
    lid.addColorStop(0, 'rgba(3, 3, 27, 0.69)');
    lid.addColorStop(1, 'rgba(3, 3, 27, 0)');
    context.fillStyle = lid;
    context.fillRect(0, 0, width, height * 0.2);

    const unit = width / 100;
    const font = (weight, size) => `${weight} ${size * unit}px "Zenosyne Sans", system-ui, sans-serif`;
    context.fillStyle = '#fff';
    context.save();
    context.translate(5 * unit, 4.5 * unit);
    context.scale(unit * 7 / 24, unit * 7 / 24);
    context.fill(new Path2D(SHARED.icon));
    context.restore();
    context.textBaseline = 'middle';
    context.font = font(700, 4.4);
    context.fillText(SHARED.title, 14 * unit, 8 * unit, 58 * unit);
    context.textAlign = 'right';
    context.font = font(500, 3.2);
    context.fillText(SHARED.when, 95 * unit, 8 * unit, 26 * unit);

    context.textBaseline = 'alphabetic';
    context.textAlign = 'left';
    const share = 90 / Math.max(SHARED.facts.length, 1);
    // As large as the longest number has room for.
    const room = (share - 3) * unit;
    context.font = font(750, 6.6);
    const longest = Math.max(1, ...SHARED.facts.map(([, value]) => context.measureText(value).width));
    const size = 6.6 * Math.min(1, room / longest);
    SHARED.facts.forEach(([label, value], index) => {
        const x = (5 + share * index) * unit;
        context.fillStyle = 'rgba(255, 255, 255, 0.8)';
        context.font = font(500, 3);
        context.fillText(label, x, height - 17 * unit, (share - 2) * unit);
        context.fillStyle = '#fff';
        context.font = font(750, size);
        context.fillText(value, x, height - 9.5 * unit);
    });
    context.fillStyle = 'rgba(255, 255, 255, 0.72)';
    context.font = font(400, 2.3);
    context.fillText('Zenosyne', 5 * unit, height - 3.6 * unit);
    if (SHARED.logo) {
        // Mapbox wants its logo on every picture of its map.
        const logo = new Image();
        logo.src = SHARED.logo;
        await logo.decode();
        const tall = 4 * unit, wide = tall * logo.width / logo.height;
        const beside = 8 * unit + context.measureText('Zenosyne').width;
        context.drawImage(logo, beside, height - 6.2 * unit, wide, tall);
    }
    context.textAlign = 'right';
    context.fillText(SHARED.credit, 95 * unit, height - 3.6 * unit, 70 * unit);
    return canvas.toDataURL('image/png').split(',')[1];
}

// `invert(1) hue-rotate(180deg)`, as the map has it on the page. Not every web
// view can draw with a filter.
function darken(context, width, height) {
    const image = context.getImageData(0, 0, width, height);
    const data = image.data;
    for (let index = 0; index < data.length; index += 4) {
        const red = 255 - data[index], green = 255 - data[index + 1], blue = 255 - data[index + 2];
        data[index] = -0.574 * red + 1.43 * green + 0.144 * blue;
        data[index + 1] = 0.426 * red + 0.43 * green + 0.144 * blue;
        data[index + 2] = 0.426 * red + 1.43 * green - 0.856 * blue;
    }
    context.putImageData(image, 0, 0);
}
