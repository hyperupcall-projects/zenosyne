// The WebView's Rust paste event does not carry clipboard files.
if (!field) return;
let loading = false;
const listener = new AbortController();
field.addEventListener("paste", async (event) => {
    const files = Array.from(event.clipboardData?.files ?? []);
    if (!files.length || field.disabled || loading) return;
    if (!event.clipboardData.getData("text/plain")) event.preventDefault();
    loading = true;
    dioxus.send(null);
    const attachments = await Promise.all(files.map(async (file) => {
        const name = file.name || "Clipboard screenshot.png";
        try {
            if (file.size > 20 * 1024 * 1024) throw new Error("File exceeds 20 MB");
            const url = await new Promise((resolve, reject) => {
                const reader = new FileReader();
                reader.onload = () => resolve(reader.result);
                reader.onerror = () => reject(reader.error);
                reader.readAsDataURL(file);
            });
            return { name, data: url.slice(url.indexOf(",") + 1) };
        } catch (error) {
            return { name, error: `${name}: ${error?.message || "Cannot read pasted file"}` };
        }
    }));
    loading = false;
    if (field.isConnected) dioxus.send(attachments);
}, { signal: listener.signal });
await new Promise((resolve) => {
    const observer = new MutationObserver(() => {
        if (field.isConnected) return;
        observer.disconnect();
        listener.abort();
        resolve();
    });
    observer.observe(document.body, { childList: true, subtree: true });
});
