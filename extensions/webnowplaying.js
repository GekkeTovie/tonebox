// NAME: WebNowPlaying (Tonebox)
// AUTHOR: Gitte Tovie (Tonebox)
// DESCRIPTION: Sends what Spotify plays to WebNowPlaying on your desktop, and lets it control the player.
// LICENSE: MIT, the same licence as Tonebox. This file is Tonebox's own code.
//
// WebNowPlaying is a small local WebSocket protocol: the Rainmeter plugin or the
// WebNowPlaying-Redux extension listens on ws://localhost:8974 and this script connects to it.
// The protocol is spoken here from its public description; no code is copied from another adapter.
//
// Why this file exists: the one Spicetify ships does not start reliably, seeks to the wrong place,
// and keeps reconnecting in a tight loop when no receiver runs. This one tries once, then waits
// longer between tries (1 s up to 30 s), and stops every timer when Spotify closes.
(function () {
  "use strict";
  if (window.__toneboxWebNowPlaying) return;

  const URL = "ws://localhost:8974";
  const TICK_MS = 500;
  const MAX_WAIT_MS = 30000;
  const HANDSHAKE_MS = 1200;

  let apiReady = 0;
  let socket = null;
  let tick = null;
  let handshake = null;
  let retry = null;
  let wait = 1000;
  let revision = null; // "1" (WNPRedux) or "legacy" (WNP for Rainmeter 0.5.0 and older)
  let stopped = false;
  let lastError = "";
  let attempts = 0;
  let sent = new Map();

  const status = {
    get connected() {
      return !!socket && socket.readyState === WebSocket.OPEN;
    },
    get revision() {
      return revision;
    },
    get attempts() {
      return attempts;
    },
    get lastError() {
      return lastError;
    },
    version: 1,
  };

  function ready() {
    return !!(window.Spicetify && Spicetify.Player && typeof Spicetify.Player.addEventListener === "function" && Spicetify.Platform && Spicetify.Platform.LibraryAPI);
  }

  function begin() {
    if (stopped) return;
    if (!ready() && apiReady < 40) {
      apiReady += 1;
      setTimeout(begin, 500);
      return;
    }
    connect();
  }

  function connect() {
    if (stopped) return;
    attempts += 1;
    let ws;
    try {
      ws = new WebSocket(URL);
    } catch (e) {
      lastError = String(e);
      schedule();
      return;
    }
    socket = ws;
    revision = null;
    sent = new Map();

    ws.onopen = () => {
      wait = 1000;
      lastError = "";
      tick = setInterval(send, TICK_MS);
      handshake = setTimeout(() => {
        if (revision === null) revision = "legacy";
      }, HANDSHAKE_MS);
    };
    ws.onmessage = (event) => {
      const text = String(event.data || "");
      if (revision === null) {
        if (text.indexOf("ADAPTER_VERSION ") === 0 && text.indexOf("WNPRLIB_REVISION ") > 0) {
          revision = text.split("WNPRLIB_REVISION ")[1].trim().split(/[; ]/)[0] || "1";
        } else {
          revision = "legacy";
        }
      }
      command(text);
      send();
    };
    ws.onclose = () => {
      closeSocket();
      schedule();
    };
    ws.onerror = () => {
      lastError = "No WebNowPlaying receiver on " + URL;
    };
  }

  function closeSocket() {
    if (tick !== null) clearInterval(tick);
    if (handshake !== null) clearTimeout(handshake);
    tick = null;
    handshake = null;
    revision = null;
    if (socket) {
      socket.onclose = null;
      socket.onerror = null;
      try {
        socket.close();
      } catch (_) {}
      socket = null;
    }
    sent = new Map();
  }

  // One attempt at a time, and a longer wait after each failure: no busy loop when nothing listens.
  function schedule() {
    if (stopped) return;
    if (retry !== null) clearTimeout(retry);
    retry = setTimeout(() => {
      retry = null;
      connect();
    }, wait);
    wait = Math.min(wait * 2, MAX_WAIT_MS);
  }

  function sendLine(key, value) {
    if (!socket || socket.readyState !== WebSocket.OPEN) return;
    const line = revision === "legacy" ? key.toUpperCase() + ":" + value : key.toUpperCase() + " " + value;
    socket.send(line);
  }

  function track() {
    const d = Spicetify.Player.data;
    return d && d.item ? d.item : null;
  }

  function durationMs() {
    if (typeof Spicetify.Player.getDuration === "function") {
      const v = Spicetify.Player.getDuration();
      if (v > 0) return v;
    }
    const item = track();
    return (item && item.duration && item.duration.milliseconds) || 0;
  }

  function clock(seconds) {
    const s = Math.max(0, Math.round(seconds));
    const h = Math.floor(s / 3600);
    const m = Math.floor((s % 3600) / 60);
    const r = s % 60;
    const two = (n) => String(n).padStart(2, "0");
    return h > 0 ? h + ":" + two(m) + ":" + two(r) : m + ":" + two(r);
  }

  function cover() {
    const item = track();
    const meta = item && item.metadata;
    const raw = (meta && meta.image_xlarge_url) || "";
    if (!raw || raw.indexOf("localfile") >= 0) return "";
    const id = raw.slice(raw.lastIndexOf(":") + 1);
    return id ? "https://i.scdn.co/image/" + id : "";
  }

  function current() {
    const item = track();
    const playing = typeof Spicetify.Player.isPlaying === "function" ? Spicetify.Player.isPlaying() : false;
    const state = !item ? "STOPPED" : playing ? "PLAYING" : "PAUSED";
    const artists = (item && item.artists ? item.artists : []).map((a) => a.name).filter(Boolean).join(", ");
    const repeat = Spicetify.Player.data && Spicetify.Player.data.repeat;
    const shuffle = !!(Spicetify.Player.data && Spicetify.Player.data.shuffle);
    return {
      STATE: state,
      TITLE: (item && item.name) || "",
      ARTIST: artists || (item && item.album && item.album.name) || "",
      ALBUM: (item && item.album && item.album.name) || "",
      COVER: cover(),
      DURATION: clock(durationMs() / 1000),
      POSITION: clock((Spicetify.Player.getProgress ? Spicetify.Player.getProgress() : 0) / 1000),
      VOLUME: Math.round((Spicetify.Player.getVolume ? Spicetify.Player.getVolume() : 0) * 100),
      REPEAT: repeat === 2 ? "ONE" : repeat === 1 ? "ALL" : "NONE",
      SHUFFLE: shuffle ? "1" : "0",
    };
  }

  function send() {
    if (!ready() || !revision || !socket || socket.readyState !== WebSocket.OPEN) return;
    const info = current();
    for (const key of Object.keys(info)) {
      const value = info[key];
      if (value === null || value === sent.get(key)) continue;
      sendLine(key, value);
      sent.set(key, value);
    }
    if (Spicetify.Platform.LibraryAPI) {
      const item = track();
      if (item && item.uri) {
        Promise.resolve(Spicetify.Platform.LibraryAPI.contains(item.uri))
          .then((r) => {
            const liked = Array.isArray(r) ? !!r[0] : !!r;
            const rating = liked ? "5" : "0";
            if (rating !== sent.get("RATING")) {
              sendLine("RATING", rating);
              sent.set("RATING", rating);
            }
          })
          .catch(() => {});
      }
    }
  }

  function command(text) {
    const space = text.indexOf(" ");
    const type = (space < 0 ? text : text.slice(0, space)).trim().toUpperCase();
    const value = space < 0 ? "" : text.slice(space + 1).trim();
    const level = Number.parseFloat(value.replace(",", "."));
    try {
      switch (type) {
        case "TOGGLE_PLAYING":
        case "PLAYPAUSE":
          Spicetify.Player.togglePlay();
          break;
        case "NEXT":
          Spicetify.Player.next();
          break;
        case "PREVIOUS":
          Spicetify.Player.back();
          break;
        case "SET_POSITION":
        case "SETPOSITION": {
          // The receiver sends a percentage; Spotify seeks in milliseconds.
          const ms = durationMs() * (Math.min(100, Math.max(0, level)) / 100);
          if (ms > 0) Spicetify.Player.seek(ms);
          break;
        }
        case "SET_VOLUME":
        case "SETVOLUME":
          Spicetify.Player.setVolume(Math.min(100, Math.max(0, level)) / 100);
          break;
        case "TOGGLE_REPEAT":
        case "REPEAT":
          Spicetify.Player.toggleRepeat();
          break;
        case "TOGGLE_SHUFFLE":
        case "SHUFFLE":
          Spicetify.Player.toggleShuffle();
          break;
        case "TOGGLE_THUMBS_UP":
        case "TOGGLETHUMBSUP":
          if (typeof Spicetify.Player.toggleHeart === "function") Spicetify.Player.toggleHeart();
          break;
        case "SET_RATING":
        case "RATING": {
          if (typeof Spicetify.Player.toggleHeart !== "function") break;
          const item = track();
          if (!item || !item.uri || !Spicetify.Platform.LibraryAPI) break;
          Spicetify.Platform.LibraryAPI.contains(item.uri).then((r) => {
            const liked = Array.isArray(r) ? !!r[0] : !!r;
            if (level >= 3 && !liked) Spicetify.Player.toggleHeart();
            if (level < 3 && liked) Spicetify.Player.toggleHeart();
          });
          break;
        }
        default:
          break;
      }
    } catch (e) {
      lastError = String(e);
      console.warn("WebNowPlaying:", e);
    }
    sent = new Map();
  }

  function close() {
    stopped = true;
    if (retry !== null) clearTimeout(retry);
    retry = null;
    closeSocket();
  }

  // A new song or a pause changes what the receiver shows; send it at once.
  const update = () => {
    sent = new Map();
    send();
  };
  if (ready()) {
    try {
      Spicetify.Player.addEventListener("songchange", update);
      Spicetify.Player.addEventListener("onplaypause", update);
    } catch (_) {}
  }
  window.addEventListener("beforeunload", close);

  window.__toneboxWebNowPlaying = status;
  console.info("WebNowPlaying (Tonebox): starting");
  begin();
})();
