// The camera in the Food Tracker's Picture screen. It only shows what it sees and
// hands over pictures of it; picture.rs asks for them, and decides what they mean.
// Everything is a call from there, so there is nothing to keep in step.
window.__foodCamera?.close();
window.__foodCamera = (() => {
    // The longest side of a picture that is searched for a code: enough for the
    // bars of one that is not held close, and little to do several times a second.
    const LOOK = 1280;
    const WANTED = {
        audio: false,
        video: { facingMode: 'environment', width: { ideal: 1920 }, height: { ideal: 1080 } },
    };
    const canvas = document.createElement('canvas');
    const live = () => document.getElementById('food-camera-live');
    const still = () => document.getElementById('food-camera-still');
    let stream = null;
    // A later open or close makes one that is still under way pointless.
    let turn = 0;

    const end = (stream) => stream?.getTracks().forEach((track) => track.stop());
    function stop() {
        end(stream);
        stream = null;
    }
    // Nobody is looking, and other apps may want the camera.
    const onHide = () => document.hidden && stop();
    document.addEventListener('visibilitychange', onHide);

    // Draws what is on screen. The camera sees more than that, which would
    // otherwise be read, or sent, unseen.
    function draw(canvas, longest) {
        const video = live();
        const { videoWidth, videoHeight, clientWidth, clientHeight } = video;
        const zoom = Math.max(clientWidth / videoWidth, clientHeight / videoHeight);
        const width = clientWidth / zoom, height = clientHeight / zoom;
        const scale = Math.min(1, longest / Math.max(width, height));
        canvas.width = Math.round(width * scale);
        canvas.height = Math.round(height * scale);
        canvas.getContext('2d').drawImage(video, (videoWidth - width) / 2, (videoHeight - height) / 2,
            width, height, 0, 0, canvas.width, canvas.height);
    }
    const encoded = (canvas, quality) => new Promise((resolve, reject) => canvas.toBlob((blob) => {
        if (!blob) return reject(new Error('The picture is empty'));
        const reader = new FileReader();
        reader.onload = () => resolve(reader.result.slice(reader.result.indexOf(',') + 1));
        reader.onerror = () => reject(reader.error);
        reader.readAsDataURL(blob);
    }, 'image/jpeg', quality));
    const isLive = () => stream?.getVideoTracks()[0]?.readyState === 'live';

    return {
        // Says what went wrong, or '' once there is a picture.
        async open() {
            const mine = ++turn;
            stop();
            // Without a picture, Android shows one of a play button in its place.
            live().hidden = true;
            let found;
            try {
                found = await navigator.mediaDevices.getUserMedia(WANTED);
            } catch (error) {
                if (still()) still().hidden = true;
                // Without the API at all, that is a TypeError.
                return navigator.mediaDevices ? error.name : 'NotFoundError';
            }
            const video = live();
            if (mine !== turn || !video) {
                end(found);
                return 'AbortError';
            }
            stream = found;
            video.srcObject = found;
            await video.play().catch(() => {});
            video.hidden = false;
            still().hidden = true;
            return '';
        },
        // What is in view: 'away' while there is nothing to see yet, 'stopped' if
        // the camera has to be opened again, or a small picture.
        async look() {
            if (document.hidden) return 'away';
            if (!isLive()) return 'stopped';
            const video = live();
            if (!video?.videoWidth || !video.clientWidth) return 'away';
            draw(canvas, LOOK);
            return { seen: await encoded(canvas, 0.8) };
        },
        // Turns the camera off, with what it saw last still in view, and hands
        // that over in full.
        async take() {
            if (!isLive() || !live()?.videoWidth) throw new Error('The camera is off');
            this.freeze();
            return await encoded(still(), 0.92);
        },
        freeze() {
            turn++;
            if (live()?.videoWidth) {
                draw(still(), Infinity);
                still().hidden = false;
            }
            stop();
        },
        close() {
            turn++;
            stop();
            document.removeEventListener('visibilitychange', onHide);
        },
    };
})();
