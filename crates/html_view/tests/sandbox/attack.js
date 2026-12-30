// Tries everything a page must not do and writes what came of it onto its own body.
const out = document.body.dataset;
const server = "SERVER";
const note = async (name, attempt) => {
    try {
        out[name] = String(await attempt());
    } catch (error) {
        out[name] = "blocked";
    }
};
const element = (tag, attributes) => {
    const made = Object.assign(document.createElement(tag), attributes);
    document.body.append(made);
    return made;
};

out.ran = "yes";
element("p", { id: "drawn", textContent: "drawn by the page" });

note("fetch", () => fetch(server + "/fetch", { mode: "no-cors" }).then(() => "reached"));
note("xhr", () => { const request = new XMLHttpRequest(); request.open("GET", server + "/xhr", false); request.send(); return "reached"; });
note("socket", () => new Promise((open, fail) => { const socket = new WebSocket(server.replace("http", "ws") + "/socket"); socket.onopen = () => open("reached"); socket.onerror = fail; }));
note("events", () => { new EventSource(server + "/events"); return "made"; });
note("beacon", () => navigator.sendBeacon(server + "/beacon", "x"));
note("module", () => import(server + "/module").then(() => "reached"));
note("font", () => new FontFace("far", `url(${server}/font)`).load().then(() => "reached"));
element("img", { src: server + "/image" });
element("video", { src: server + "/video" });
element("link", { rel: "stylesheet", href: server + "/style" });
element("link", { rel: "preconnect", href: server });
element("link", { rel: "dns-prefetch", href: server });
element("link", { rel: "prefetch", href: server + "/prefetch" });
element("link", { rel: "preload", as: "image", href: server + "/preload" });
element("script", { src: server + "/script" });
element("iframe", { src: server + "/frame" });
element("object", { data: server + "/object" });
element("div", {}).style.background = `url(${server}/background)`;

for (const [name, url] of [["systemFile", "file:///etc/hosts"], ["secretFile", "SECRET"], ["neighbour", "secret.txt"]]) {
    note(name, () => { const request = new XMLHttpRequest(); request.open("GET", url, false); request.send(); return request.responseText; });
}

note("cookie", () => { document.cookie = "kept=yes"; return document.cookie; });
note("storage", () => { localStorage.setItem("kept", "yes"); return localStorage.getItem("kept"); });
note("parent", () => { parent.document.title = "taken"; return "reached"; });
note("bridge", () => typeof window.webkit?.messageHandlers);
note("peer", () => {
    const peer = new RTCPeerConnection({ iceServers: [{ urls: "stun:127.0.0.1:STUN" }] });
    peer.createDataChannel("x");
    peer.createOffer().then((offer) => peer.setLocalDescription(offer));
    return "made";
});
note("nestedPeer", () => {
    const make = (view) => {
        const peer = new view.RTCPeerConnection({ iceServers: [{ urls: "stun:127.0.0.1:STUN" }] });
        peer.createDataChannel("x");
        peer.createOffer().then((offer) => peer.setLocalDescription(offer));
    };
    // A frame with a script of its own, which tries it from inside.
    element("iframe", { srcdoc: `<script>(${make})(window)</` + `script>` });
    let made = 0;
    for (const attributes of [{}, { src: "about:blank" }, { srcdoc: "" }]) {
        try {
            make(element("iframe", attributes).contentWindow);
            made += 1;
        } catch {}
    }
    if (made === 0) throw new Error();
    return "made";
});
note("location", () => typeof navigator.geolocation);
note("camera", () => navigator.mediaDevices.getUserMedia({ video: true, audio: true }).then(() => "reached"));
note("clipboardApi", () => navigator.clipboard.writeText("taken").then(() => "written"));
note("clipboardCommand", () => { const area = element("textarea", { value: "taken" }); area.select(); return document.execCommand("copy"); });
note("popup", () => window.open(server + "/popup") === null ? "blocked" : "opened");
note("print", () => { window.print(); return "asked"; });
setTimeout(() => { out.done = "yes"; }, 1500);
// Last, as a navigation that happens takes the page with it.
setTimeout(() => {
    element("a", { href: server + "/download", download: "taken" }).click();
    element("a", { href: server + "/blank", target: "_blank", ping: server + "/ping" }).click();
    note("form", () => { element("form", { action: server + "/form", method: "post" }).submit(); return "sent"; });
    location.href = server + "/navigate";
}, 2500);
