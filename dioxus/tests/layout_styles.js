// Links the sheets of `LAYOUT` in src/style.rs, in the order the app has them.
(() => {
    const request = new XMLHttpRequest();
    request.open('GET', '../src/style.rs', false);
    request.send();
    const layout = request.responseText.split('const LAYOUT: &str = concat!(')[1].split(');')[0];
    for (const [, file] of layout.matchAll(/include_str!\("\.\.\/assets\/(.+?)"\)/g)) {
        document.write(`<link rel="stylesheet" href="../assets/${file}">`);
    }
})();
