// Helper installed into the running Spotify page (through its debugging port).
// It only reads Spotify's own state and calls Spotify's own player functions,
// so Spotify's engine keeps doing the streaming, the ads and the rules.
window.__tonebox = (() => {
  const V = 26;
  // Only watch Spotify's own privacy switch when Discord sharing is enabled.
  let privateSession = null, unwatch = null, generation = 0;
  function presenceFields(watch, portrait) {
    if (!watch) {
      ++generation;
      try { unwatch?.(); } catch (_) {}
      unwatch = null; privateSession = null;
      return {};
    }
    if (!unwatch) {
      const current = ++generation;
      privateSession = null;
      try {
        const cancel = Spicetify.Platform.PrivateSessionAPI?.subscribeToPrivateSession?.(value => {
          if (current === generation) privateSession = typeof value === "boolean" ? value : null;
        });
        if (typeof cancel === "function") unwatch = cancel;
      } catch (_) { privateSession = null; }
    }
    const images = portrait && privateSession === false && Spicetify.Platform.initialUser?.images;
    return { private_session: privateSession, profile_image: firstImg(images) };
  }
  const img = (u) => {
    if (!u) return "";
    if (u.startsWith("spotify:image:")) return "https://i.scdn.co/image/" + u.slice(14);
    if (u.startsWith("spotify:mosaic:"))
      return u.slice(15).split(":").map((id) => "https://i.scdn.co/image/" + id).join("|");
    return u;
  };
  const firstImg = (list) => {
    if (!Array.isArray(list) || !list.length) return "";
    const std = list.find((i) => i.label === "standard") || list.find((i) => (i.width || i.height || 300) >= 200) || list[0];
    return img(std.url || "");
  };
  // Own playlist covers are either Spotify's generated collage (spotify:mosaic:) or an uploaded photo (spotify:image:).
  const hasCustomImage = (list) => Array.isArray(list) && list.some((i) => String(i?.url || "").startsWith("spotify:image:"));
  const coverSrc = (cov) => {
    const s = cov?.sources || [];
    const best = s.find((x) => x.width === 300) || s[0];
    return best ? img(best.url) : "";
  };
  const artistsOf = (list) => (list || []).map((a) => ({ name: a.name || a.profile?.name || "", uri: a.uri || "" }));
  const typeLabel = { playlist: "Playlist", album: "Album", artist: "Artist", show: "Podcast", folder: "Folder", audiobook: "Audiobook", track: "Song" };

  const fromPlatformTrack = (t, i) => ({
    uri: t.uri || "",
    uid: t.uid || "",
    name: t.name || "",
    artists: artistsOf(t.artists),
    album: { name: t.album?.name || "", uri: t.album?.uri || "" },
    ms: t.duration?.milliseconds || 0,
    img: firstImg(t.album?.images),
    added: (t.addedAt || "").slice(0, 10),
    idx: i,
    playable: t.isPlayable !== false,
    explicit: !!t.isExplicit,
  });

  // Audio analysis is slow and rate limited: cache it per track URI in this page session.
  const audioCache = new Map();
  const clamp01 = (x) => Math.max(0, Math.min(1, x));
  const parseAudioFit = (d) => {
    if (!d) return null;
    const t = d.track || d;
    const tempo = Number(t.tempo ?? d.tempo);
    if (!Number.isFinite(tempo) || tempo < 40 || tempo > 240) return null;
    const loud = Number(t.loudness ?? d.loudness);
    // Audio analysis has no energy/valence: loudness and major/minor key are honest proxies.
    const energy = Number.isFinite(loud) ? clamp01((loud + 60) / 60) : 0.5;
    const mode = Number(t.mode ?? d.mode);
    const mood = mode === 1 ? 0.7 : mode === 0 ? 0.3 : 0.5;
    return { tempo, energy, mood };
  };
  const audioFor = async (uri) => {
    if (!uri || !uri.startsWith("spotify:track:")) return null;
    if (audioCache.has(uri)) return audioCache.get(uri);
    let fit = null;
    try {
      if (typeof Spicetify.getAudioData === "function") {
        const p = Spicetify.getAudioData(uri);
        const d = await Promise.race([p, new Promise((_, rej) => setTimeout(() => rej(new Error("audio timeout")), 3000))]);
        fit = parseAudioFit(d);
      }
    } catch (e) {
      fit = null;
    }
    if (audioCache.size > 400) audioCache.clear();
    audioCache.set(uri, fit);
    return fit;
  };
  const recListOf = (r) => {
    if (!r) return [];
    if (Array.isArray(r)) return r;
    for (const k of ["recommendedTracks", "tracks", "recommendations", "items", "results", "recommendedItems"]) {
      if (Array.isArray(r[k])) return r[k];
    }
    for (const k of ["data", "result", "playlist", "response"]) {
      if (r[k]) {
        const x = recListOf(r[k]);
        if (x.length) return x;
      }
    }
    return [];
  };
  const recTrackFrom = (raw) => {
    if (!raw || typeof raw !== "object") return null;
    let t = raw.track || raw.trackMetadata || raw.metadata || raw.item || raw;
    if (t && !t.uri && t.id && typeof t.id === "string" && t.id.length > 10) t = { ...t, uri: "spotify:track:" + t.id };
    const uri = String(t.uri || raw.uri || raw.trackUri || raw.track_uri || "").trim();
    if (!uri.startsWith("spotify:track:")) return null;
    const rawArtists = t.artists?.items || t.artists || raw.artists || [];
    const artists = (Array.isArray(rawArtists) ? rawArtists : []).map((a) =>
      typeof a === "string" ? { name: a, uri: "" } : { name: a.name || a.profile?.name || "", uri: a.uri || "" }
    ).filter((a) => a.name);
    const albumRaw = t.albumOfTrack || t.album || raw.album || {};
    const album = typeof albumRaw === "string" ? { name: albumRaw, uri: "" } : { name: albumRaw.name || raw.albumName || "", uri: albumRaw.uri || "" };
    const dur = t.duration?.milliseconds ?? t.duration?.totalMilliseconds ?? t.duration_ms ?? (typeof t.duration === "number" ? t.duration : 0) ?? raw.duration_ms ?? 0;
    const imgs = Array.isArray(t.album?.images) ? t.album.images : Array.isArray(t.albumOfTrack?.coverArt?.sources) ? t.albumOfTrack.coverArt.sources : Array.isArray(raw.images) ? raw.images : [];
    const name = String(t.name || t.title || raw.name || raw.title || "").trim();
    if (!name) return null;
    return {
      uri, name, artists, album,
      ms: Number(dur) || 0,
      img: firstImg(imgs) || (typeof t.img === "string" ? t.img : ""),
      added: "", idx: 0,
      playable: t.isPlayable !== false && t.playability?.playable !== false,
      explicit: !!(t.isExplicit || t.explicit || t.contentRating?.label === "EXPLICIT"),
      source: "spotify", audio: null,
    };
  };
  // The installed Spotify client is the authority. Never guess a listener's playlist ID
  // from a search result, a localized name, or somebody else's Discover Weekly link.
  const account = () => String(("username" in Spicetify.Platform ? Spicetify.Platform.username : Spicetify.Platform.initialUser?.username) || "");
  const validPlaylist = uri => /^spotify:playlist:[A-Za-z0-9]{22}$/.test(uri || "");
  const failure = e => {
    const status = Number(e?.status || e?.statusCode || e?.response?.status);
    if (status === 429) return "limited";
    if ([401, 403, 404].includes(status)) return "unavailable";
    return "failed";
  };
  const imageFailure = (e, action) => {
    const status = Number(e?.status || e?.statusCode || e?.response?.status);
    if (status === 429) return "Spotify is rate-limiting changes; try again later";
    if (status === 401 || status === 403) return "Spotify did not allow this change";
    if (status === 400 || status === 413) return "Spotify refused the image; choose a smaller JPEG or PNG";
    if (status === 404) return "Spotify could not find this playlist";
    const message = String(e?.message || e || "").trim();
    return message ? `Spotify ${action} failed: ${message}` : `Spotify ${action} failed`;
  };
  // Common checks for playlist writes: ready account, APIs available, own playlist, editable.
  const playlistWriteTarget = async (uri, required, rootRequired = [], unavailable = "this Spotify version cannot change playlist images", lockMessage = "you can only change the image of a playlist you own") => {
    const who = account();
    if (!who) throw new Error("Spotify is not ready; try again");
    const api = Spicetify.Platform.PlaylistAPI;
    const root = Spicetify.Platform.RootlistAPI;
    if (!api || typeof api.getMetadata !== "function" || !required.every((m) => typeof api[m] === "function")
      || !rootRequired.every((m) => typeof root?.[m] === "function")) {
      throw new Error(unavailable);
    }
    let meta;
    try {
      meta = await api.getMetadata(uri);
    } catch (e) {
      throw new Error(imageFailure(e, "playlist lookup"));
    }
    if (!meta) throw new Error("Spotify could not find this playlist");
    const own = !!(meta.isOwnedBySelf || (meta.owner?.username && meta.owner.username === who));
    if (!own || meta.canEditMetadata === false) {
      throw new Error(lockMessage);
    }
    return {api, root};
  };
  const retrySeconds = e => {
    const h = e?.response?.headers || e?.headers;
    const raw = h?.get?.("Retry-After") || h?.["retry-after"] || e?.retryAfter;
    const n = Number(raw) || (raw ? (Date.parse(raw) - Date.now()) / 1000 : 0);
    return Math.max(60, Math.min(2147483647, Math.ceil(Number.isFinite(n) ? n : 60)));
  };
  // An account-wide Retry-After also applies if the person tries a different playlist.
  const rateLimits = new Map();
  const remaining = who => Math.max(0, Math.ceil(((rateLimits.get(who)||0)-Date.now())/1000));
  const block = (who, seconds) => {
    for (const [id,until] of rateLimits) if (until<=Date.now()) rateLimits.delete(id);
    rateLimits.set(who,Date.now()+seconds*1000);
  };
  // getMetadata may serve the client's cached copy. Ask Spotify to resync first when opening a playlist.
  const resyncPlaylist = async uri => {
    const p = Spicetify.Platform.PlaylistAPI;
    if (!p || typeof p.resync !== "function") return null;
    try { await p.resync(uri); return null; }
    catch (e) { return e; }
  };
  const playlistHeader = (m, uri, who) => {
    const own = !!(m.isOwnedBySelf || (m.owner?.username && who && m.owner.username === who));
    return {name:m.name||"",sub:"Playlist",desc:m.description||"",owner:m.owner?.displayName||m.owner?.name||"",img:firstImg(m.images),ctx:uri,source_account:who,own,editable:own && m.canEditMetadata !== false,custom_img:own && hasCustomImage(m.images),published:!!m.isPublished};
  };
  const readPlaylistMeta = async (uri, refresh, alreadyLimited) => {
    let m = {}, retry = alreadyLimited, status = retry ? "limited" : "";
    if (!status && refresh) {
      const e = await resyncPlaylist(uri);
      if (e && failure(e) === "limited") { status = "limited"; retry = retrySeconds(e); }
    }
    if (!status) try {
      m = await Spicetify.Platform.PlaylistAPI.getMetadata(uri) || {};
    } catch (e) {
      status = failure(e); retry = status === "limited" ? retrySeconds(e) : 0;
    }
    return {m, status, retry};
  };
  const readPlaylistItems = async (uri, limit, who, m, status = "", retry = 0) => {
    let c = {};
    if ((!status || status === "failed") && who === account()) {
      try {
        c = await Spicetify.Platform.PlaylistAPI.getContents(uri, {limit}) || {};
        status = !Array.isArray(c.items) ? "failed" :
          !c.items.length && (c.totalLength > 0 || m.totalLength > 0) ? "unavailable" : "";
      } catch (e) { status = failure(e); retry = status === "limited" ? retrySeconds(e) : 0; }
    }
    const tracks = status ? [] : c.items.slice(0,limit).flatMap((t,i) => t?.uri ? [fromPlatformTrack(t,i)] : []);
    if (!status && c.items.length && !tracks.length) status = "unavailable";
    return {c, tracks, status, retry};
  };
  const api = {
    v: V,
    async info() {
      let product = "";
      try {
        const ps = await Spicetify.Platform.ProductStateAPI.getValues();
        product = ps?.catalogue || ps?.type || "";
      } catch (e) {}
      return {
        user: Spicetify.Platform.initialUser?.displayName || Spicetify.Platform.username || "",
        account: account(),
        product,
        spotify: Spicetify.Platform.version || "",
        spicetify: Spicetify.Config?.version || "",
        theme: Spicetify.Config?.current_theme || "",
        scheme: Spicetify.Config?.color_scheme || "",
        extensions: Spicetify.Config?.extensions || [],
        apps: Spicetify.Config?.custom_apps || [],
      };
    },
    state(watch = false, portrait = false) {
      // An engine whose Spicetify part did not load has no Platform: that is a broken engine, and
      // the window says so. A page that simply has nothing playing has a player without data yet;
      // that is not an error, it is "nothing playing".
      if (!Spicetify.Platform || !Object.keys(Spicetify.Platform).length) throw new Error("Spicetify.Platform is empty");
      const P = Spicetify.Player;
      const safe = (f, d) => {
        try {
          const v = f();
          return v === undefined || v === null ? d : v;
        } catch (e) {
          return d;
        }
      };
      const d = safe(() => P.data, {}) || {};
      const it = d.item || {};
      const md = it.metadata || {};
      const r = d.restrictions || {};
      return {
        ...presenceFields(watch, portrait),
        live_account: account(),
        playing: !!safe(() => P.isPlaying(), false),
        pos: safe(() => P.getProgress(), 0) || 0,
        dur: safe(() => P.getDuration(), 0) || 0,
        vol: safe(() => P.getVolume(), 0) ?? 0,
        shuffle: !!safe(() => P.getShuffle(), false),
        repeat: safe(() => P.getRepeat(), 0) || 0,
        heart: !!safe(() => P.getHeart(), false),
        // Same test Spotify's own code uses: metadata.is_advertisement === "true".
        ad: md.is_advertisement === "true",
        uri: it.uri || "",
        name: it.name || md.title || "",
        artists: artistsOf(it.artists).length ? artistsOf(it.artists) : [{ name: md.artist_name || "", uri: md.artist_uri || "" }],
        album: { name: it.album?.name || md.album_title || "", uri: it.album?.uri || md.album_uri || "" },
        img: img(md.image_url || "") || firstImg(it.album?.images || it.images),
        big: img(md.image_xlarge_url || md.image_large_url || ""),
        ctx: d.context?.uri || md.context_uri || "",
        canNext: r.canSkipNext !== false,
        canPrev: r.canSkipPrevious !== false,
        canSeek: r.canSeek !== false,
        canShuffle: r.canToggleShuffle !== false,
        buffering: !!d.isBuffering,
      };
    },
    async library(offset = 0, expectedAccount = "") {
      const who = account();
      // One shared first page serves both the sidebar and Home. Further pages are explicit.
      const empty = {account:who, cards:[], spotify:[], personalized:[], next:null, status:"ok", retry:0};
      if (!who || !Number.isSafeInteger(offset) || offset < 0 || offset >= 12000 || ((offset || expectedAccount) && who !== expectedAccount)) return {...empty, status:"changed"};
      if (remaining(who)) {
        return {...empty, status:"limited", retry:remaining(who)};
      }
      let L;
      try { L = await Spicetify.Platform.LibraryAPI.getContents({ limit: 300, offset }); }
      catch (e) {
        const status = failure(e), retry = status === "limited" ? retrySeconds(e) : 0;
        if (retry) block(who,retry);
        return {...empty, status, retry};
      }
      if (who !== account()) return {...empty, status:"changed"};
      if (!Array.isArray(L?.items)) return {...empty, status:"failed"};
      const seen = new Set(), cards = [], spotify = [], personalized = [];
      for (const x of L.items.slice(0,300)) {
        if (!x || typeof x.uri !== "string" || seen.has(x.uri) || (x.type === "playlist" && !validPlaylist(x.uri))) continue;
        seen.add(x.uri);
        const owner = x.owner || {};
        cards.push({
          type: x.type, uri: x.uri, name: x.name || "",
          sub: (typeLabel[x.type] || x.type) + (owner.displayName || owner.name ? " • " + (owner.displayName || owner.name) : x.artists?.[0]?.name ? " • " + x.artists[0].name : x.publisher?.name ? " • " + x.publisher.name : ""),
          img: firstImg(x.images), pinned: !!x.pinned, edit: !!x.canAddTo, own: !!x.isOwnedBySelf,
          editable: x.type === "playlist" && !!x.isOwnedBySelf && (typeof x.canEditMetadata === "boolean" ? x.canEditMetadata : x.canAddTo !== false),
          custom_img: x.type === "playlist" && !!x.isOwnedBySelf && hasCustomImage(x.images),
        });
        if (!who || x.type !== "playlist" || !validPlaylist(x.uri)) continue;
        if (x.isPersonalized === true) personalized.push(x.uri);
        else if (owner.uri === "spotify:user:spotify" || owner.username === "spotify" || owner.id === "spotify") spotify.push(x.uri);
      }
      const end = offset + Math.min(L.items.length,300);
      const total = [L.totalLength,L.totalCount,L.total].find(v => Number.isSafeInteger(v) && v >= 0);
      const more = L.items.length > 0 && (total === undefined ? L.items.length >= 300 : end < total);
      return {...empty,cards,spotify,personalized,next:who && more && end < 12000 ? end : null,truncated:more && end>=12000};
    },
    // One bounded, metadata-only scan of the same visible Recently played collection.
    // Only explicit playlist entities and explicit playlist context objects count: don't infer
    // a playlist by track title/album, inspect hidden navigation or look up guessed IDs.
    async historyPlaylists(expected) {
      const who=account();
      const empty={account:who,cards:[],spotify:[],personalized:[],next:null,status:"ok",retry:0};
      if (!who || who!==expected) return {...empty,status:"changed"};
      if (remaining(who)) return {...empty,status:"limited",retry:remaining(who)};
      if (typeof Spicetify.Platform.PlayHistoryAPI?.getContents!=="function") return {...empty,status:"unavailable"};
      let r;
      try {r=await Spicetify.Platform.PlayHistoryAPI.getContents({limit:50,offset:0});}
      catch(e){const status=failure(e),retry=status==="limited"?retrySeconds(e):0;if(retry)block(who,retry);return {...empty,status,retry};}
      if(account()!==who) return {...empty,status:"changed"};
      if(!Array.isArray(r?.items)) return {...empty,status:"failed"};
      const seen=new Set(),cards=[],spotify=[],personalized=[];
      const clean=(s,n)=>typeof s==="string"?s.replace(/[\x00-\x1f\x7f]/g,"").trim().slice(0,n):"";
      for(const row of r.items.slice(0,50)) {
        const x=row?.type==="playlist"?row:row?.context;
        if(!x || !validPlaylist(x.uri) || seen.has(x.uri)) continue;
        seen.add(x.uri);
        const owner=x.owner||{};
        const name=clean(x.name,160)||"Recent playlist (…"+x.uri.slice(-6)+")";
        const creator=clean(owner.displayName||owner.name,120);
        cards.push({type:"playlist",uri:x.uri,name,sub:"Recently played"+(creator?" • "+creator:""),img:"",pinned:false,edit:false,own:false});
        if(x.isPersonalized===true) personalized.push(x.uri);
        else if(owner.uri==="spotify:user:spotify" || owner.username==="spotify" || owner.id==="spotify") spotify.push(x.uri);
      }
      return {...empty,cards,spotify,personalized};
    },
    async liked() {
      const r = await Spicetify.Platform.LibraryAPI.getTracks({ limit: 1000, offset: 0 });
      return { name: "Liked Songs", sub: "Playlist", owner: "", img: "", ctx: "spotify:collection:tracks", tracks: (r.items || []).map(fromPlatformTrack) };
    },
    // A user-selected real playlist, using the same client read as every playlist.
    // No dispatch based on Free/Premium, automatic playback or private endpoint fallback.
    async weekly(uri, expected) {
      if (!expected || expected !== account() || !validPlaylist(uri)) throw Error("Weekly account or playlist changed");
      const data = await api.playlist(uri, 100);
      if (account() !== expected || data.source_account !== expected) throw Error("Weekly account changed");
      // Project display-only metadata. Do not retain track payloads, descriptions, images,
      // preview URLs, account profiles or audio analysis; the weekly table needs none of them.
      const text=(s,n)=>typeof s==="string"?s.slice(0,n):"";
      const media=/^spotify:(track|episode):[A-Za-z0-9]{22}$/;
      const ref=(s,kind)=>typeof s==="string" && s.startsWith("spotify:"+kind+":") &&
        /^[A-Za-z0-9]{22}$/.test(s.slice(("spotify:"+kind+":").length)) ? s : "";
      const tracks=data.tracks.filter(t=>media.test(t.uri)).map(t=>({
        uri:t.uri,uid:text(t.uid,256),name:text(t.name,512),ms:Number.isFinite(t.ms)?t.ms:0,idx:t.idx,
        playable:t.playable,explicit:t.explicit,album:{name:text(t.album?.name,512),uri:ref(t.album?.uri,"album")},
        artists:t.artists.slice(0,32).map(a=>({name:text(a.name,256),uri:ref(a.uri,"artist")}))
      }));
      return {ctx:uri,source_account:expected,name:text(data.name,512),tracks,
        items_status:!data.items_status && data.tracks.length && !tracks.length?"unavailable":data.items_status,
        retry_seconds:data.retry_seconds,truncated:data.truncated,partial:!!data.partial || tracks.length!==data.tracks.length};

    },
    async playlist(uri, limit = 1000, refresh = false) {
      const who = account();
      const alreadyLimited = remaining(who);
      const {m, status: metaStatus, retry: metaRetry} = await readPlaylistMeta(uri, refresh, alreadyLimited);
      // Use only the client's existing authorized collection command; no alternate endpoints.
      const items = await readPlaylistItems(uri, limit, who, m, metaStatus, metaRetry);
      const {c, tracks} = items;
      const status = items.status, retry = items.retry;
      if (who !== account()) throw Error("Spotify account changed; reopen the playlist.");
      if (retry && !alreadyLimited) block(who,retry);
      return {...playlistHeader(m, uri, who),
        partial:!status && (tracks.length < Math.min(limit,c.items.length) || c.items.length < Math.min(limit,c.totalLength || m.totalLength || 0)),
        truncated:!status && (c.items.length > limit || c.totalLength > limit || m.totalLength > limit),
        tracks,items_status:status,retry_seconds:retry};
    },
    // Refresh an open playlist: resync, then read its header and track list. The app compares
    // the tracks and leaves the open page untouched when they are unchanged.
    async playlistRefresh(uri) {
      if (!validPlaylist(uri)) throw new Error("that is not a playlist");
      const who = account();
      const wait = remaining(who);
      if (wait) throw new Error(`Spotify asked us to wait ${wait} seconds before refreshing`);
      const {m, status, retry} = await readPlaylistMeta(uri, true, 0);
      if (status) {
        if (retry) block(who, retry);
        throw new Error(status === "limited" ? `Spotify asked us to wait ${retry} seconds before refreshing`
          : status === "unavailable" ? "Spotify could not read this playlist" : "Spotify could not refresh this playlist");
      }
      const limit = 1000;
      const items = await readPlaylistItems(uri, limit, who, m, "", 0);
      if (who !== account()) throw new Error("Spotify account changed; reopen the playlist.");
      if (items.retry) block(who, items.retry);
      const {c, tracks, status: itemStatus, retry: itemRetry} = items;
      return {...playlistHeader(m, uri, who),
        partial:!itemStatus && (tracks.length < Math.min(limit,c.items.length) || c.items.length < Math.min(limit,c.totalLength || m.totalLength || 0)),
        truncated:!itemStatus && (c.items.length > limit || c.totalLength > limit || m.totalLength > limit),
        tracks,items_status:itemStatus,retry_seconds:itemRetry};
    },
    async album(uri) {
      const r = await Spicetify.GraphQL.Request(Spicetify.GraphQL.Definitions.getAlbum, { uri, locale: "", offset: 0, limit: 300 });
      const u = r.data.albumUnion;
      const img0 = coverSrc(u.coverArt);
      const tracks = (u.tracksV2?.items || u.tracks?.items || []).map((w, i) => {
        const t = w.track || w;
        return {
          uri: t.uri, uid: w.uid || "", name: t.name,
          artists: artistsOf(t.artists?.items),
          album: { name: u.name, uri },
          ms: t.duration?.totalMilliseconds || 0, img: img0, added: "", idx: i,
          playable: t.playability?.playable !== false, explicit: t.contentRating?.label === "EXPLICIT",
        };
      });
      return { name: u.name, sub: ({ ALBUM: "Album", SINGLE: "Single", EP: "EP", COMPILATION: "Compilation" })[u.type] || "Album", owner: (u.artists?.items || []).map((a) => a.profile?.name).join(", "), year: (u.date?.isoString || "").slice(0, 4), img: img0, ctx: uri, tracks };
    },
    async artist(uri) {
      const r = await Spicetify.GraphQL.Request(Spicetify.GraphQL.Definitions.queryArtistOverview, { uri, locale: "", includePrerelease: false });
      const u = r.data.artistUnion;
      const tracks = (u.discography?.topTracks?.items || []).map((w, i) => {
        const t = w.track || {};
        return {
          uri: t.uri, uid: w.uid || "", name: t.name,
          artists: artistsOf(t.artists?.items),
          album: { name: t.albumOfTrack?.name || "", uri: t.albumOfTrack?.uri || "" },
          ms: t.duration?.totalMilliseconds || 0, img: coverSrc(t.albumOfTrack?.coverArt), added: "", idx: i,
          playable: t.playability?.playable !== false, explicit: t.contentRating?.label === "EXPLICIT",
        };
      });
      const rel = [];
      for (const key of ["albums", "singles", "popularReleasesAlbums"]) {
        for (const w of u.discography?.[key]?.items || []) {
          const a = w.releases?.items?.[0] || w;
          if (a?.uri && !rel.find((x) => x.uri === a.uri))
            rel.push({ type: "album", uri: a.uri, name: a.name || "", sub: ((a.date?.year || "") + " • " + (a.type || "Album")).replace(/^ • /, ""), img: coverSrc(a.coverArt), pinned: false });
        }
      }
      return {
        name: u.profile?.name || "", sub: "Artist", owner: (u.stats?.monthlyListeners ? u.stats.monthlyListeners.toLocaleString("en-US") + " monthly listeners" : ""),
        img: (u.visuals?.avatarImage?.sources || [])[0]?.url || "", ctx: uri, tracks, related: rel.slice(0, 12),
      };
    },
    async search(q) {
      const r = await Spicetify.GraphQL.Request(Spicetify.GraphQL.Definitions.searchModalResults, {
        searchTerm: q, offset: 0, limit: 30, numberOfTopResults: 30, includeAudiobooks: false,
        includePreReleases: false, includeArtistHasConcertsField: false, includeLocalConcertsField: false, includeAuthors: false,
      });
      const items = r.data.searchV2?.topResultsV2?.itemsV2 || [];
      const tracks = [], cards = [];
      for (const w of items) {
        const d = w.item?.data || {};
        switch (d.__typename) {
          case "Track":
            tracks.push({ uri: d.uri, uid: "", name: d.name, artists: artistsOf(d.artists?.items), album: { name: d.albumOfTrack?.name || "", uri: d.albumOfTrack?.uri || "" }, ms: d.duration?.totalMilliseconds || 0, img: coverSrc(d.albumOfTrack?.coverArt), added: "", idx: tracks.length, playable: true, explicit: false });
            break;
          case "Album":
            cards.push({ type: "album", uri: d.uri, name: d.name, sub: "Album" + (d.artists?.items?.[0]?.profile?.name ? " • " + d.artists.items[0].profile.name : ""), img: coverSrc(d.coverArt), pinned: false });
            break;
          case "Playlist":
            cards.push({ type: "playlist", uri: d.uri, name: d.name, sub: "Playlist" + (d.ownerV2?.data?.name ? " • " + d.ownerV2.data.name : ""), img: coverSrc(d.images?.items?.[0]), pinned: false });
            break;
          case "Artist":
            cards.push({ type: "artist", uri: d.uri, name: d.profile?.name || "", sub: "Artist", img: coverSrc(d.visuals?.avatarImage), pinned: false });
            break;
        }
      }
      return { tracks, cards };
    },
    // Suggested songs for a playlist: Spotify's own playlist extender first, then top tracks of
    // artists already in the playlist when that service gives nothing usable. A small sample of
    // audio analysis adds real tempo and honest loudness/key proxies.
    async recommendations(uri, sampleUris, artistUris) {
      let candidates = [];
      let payloadSource = "spotify";
      try {
        const r = await Spicetify.CosmosAsync.post("https://spclient.wg.spotify.com/playlistextender/extendp/", {
          playlistURI: uri, trackSkipIDs: [], numResults: 20,
        });
        candidates = recListOf(r).map(recTrackFrom).filter(Boolean);
      } catch (e) {
        candidates = [];
      }
      if (!candidates.length && Array.isArray(artistUris) && artistUris.length) {
        payloadSource = "artist";
        for (const au of artistUris.slice(0, 3)) {
          try {
            const page = await api.artist(au);
            for (const t of page.tracks || []) {
              if (t && t.uri && t.name) candidates.push({ ...t, source: "artist", audio: null });
            }
          } catch (e) {}
        }
      }
      const seen = new Set();
      candidates = candidates.filter((c) => {
        if (!c || !c.uri || seen.has(c.uri)) return false;
        seen.add(c.uri);
        return true;
      }).slice(0, 12);
      const samples = (Array.isArray(sampleUris) ? sampleUris : []).filter((u) => u && u.startsWith("spotify:track:")).slice(0, 4);
      const seedAudio = [];
      for (let i = 0; i < samples.length; i += 3) {
        const batch = samples.slice(i, i + 3);
        const fits = await Promise.all(batch.map((u) => audioFor(u)));
        batch.forEach((u, j) => { if (fits[j]) seedAudio.push({ uri: u, ...fits[j] }); });
      }
      const top = candidates.slice(0, 8);
      for (let i = 0; i < top.length; i += 3) {
        const batch = top.slice(i, i + 3);
        const fits = await Promise.all(batch.map((c) => audioFor(c.uri)));
        batch.forEach((c, j) => { if (fits[j]) c.audio = fits[j]; });
      }
      return { source: payloadSource, candidates, seed_audio: seedAudio, seed_total: samples.length };
    },
    // The lyrics Spotify itself shows for the song that plays, from its own lyrics service.
    async lyrics() {
      const it = Spicetify.Player.data?.item;
      if (!it || !it.uri || !it.uri.startsWith("spotify:track:")) return { why: "none", name: "", artist: "", sync: "", lines: [] };
      const id = it.uri.split(":")[2];
      const market = (Spicetify.Locale && Spicetify.Locale.getLocale && Spicetify.Locale.getLocale()) || "NL";
      const empty = { why: "missing", name: it.name || "", artist: it.artists?.[0]?.name || "", sync: "", lines: [] };
      let r;
      try {
        r = await Spicetify.CosmosAsync.get("https://spclient.wg.spotify.com/color-lyrics/v2/track/" + id + "?format=json&vocalRemoval=false&market=" + market);
      } catch (e) {
        return empty;
      }
      // Word moments ride along when Spotify sends them (its `syllables` list). It is empty for
      // every track checked so far; the app then lights only the line.
      const lines = (r?.lyrics?.lines || [])
        .map((l) => ({
          ms: parseInt(l.startTimeMs || "0", 10) || 0,
          words: String(l.words || "").trim(),
          syllables: (Array.isArray(l.syllables) ? l.syllables : [])
            .map((s) => ({ ms: parseInt(s.startTimeMs || s.startTime || "0", 10) || 0, text: String(s.text || s.words || "") }))
            .filter((s) => s.text.trim()),
        }))
        .filter((l) => l.words);
      return {
        why: lines.length ? "ok" : "missing",
        name: it.name || "",
        artist: it.artists?.[0]?.name || "",
        sync: r?.lyrics?.syncType || "",
        lines,
      };
    },
    // The devices Spotify can play on, as its own "Connect to a device" list shows them.
    devices() {
      const C = Spicetify.Platform.ConnectAPI;
      const st = C.getState ? C.getState() : {};
      return {
        status: st.connectionStatus || "",
        devices: (st.devices || []).map((d) => ({
          id: d.id || "",
          name: d.name || "",
          type: d.type || "",
          active: !!d.isActive,
          local: !!d.isLocal,
          zeroconf: !!d.isZeroconf,
          cast: !!(d.incarnation?.available || []).includes("cast") || !!d.isZeroconf,
          localNet: !!d.isLocalNetwork,
          disabled: !!d.isDisabled,
          reason: d.statusReason || "",
          brand: d.brandDisplayName || "",
          model: d.modelDisplayName || "",
        })),
      };
    },
    // Hand playback to a device, the way Spotify's own list does it. This computer is not a target
    // of a transfer: Spotify's own list asks it to pull the playback, and a transfer to it is
    // accepted without moving anything. So it is asked to pull, and the result is checked.
    async transfer(id) {
      const C = Spicetify.Platform.ConnectAPI;
      const state = () => (C.getState ? C.getState() : {});
      const dev = (state().devices || []).find((d) => d.id === id) || {};
      if (dev.isLocal) {
        const T = Spicetify.Platform.ConnectTransferAPI;
        if (!T || !T.pullToLocalDevice) throw new Error("This Spotify cannot move the playback to this computer. Start Spotify on this computer and choose the song here.");
        await T.pullToLocalDevice({}, "move-playback");
      } else {
        await C.transferPlayback(id);
      }
      // Spotify answers a request even when it leaves the playback where it was, so wait until this
      // device really plays it. If it does not, say why instead of pretending it worked.
      for (let i = 0; i < 20; i++) {
        await new Promise((r) => setTimeout(r, 250));
        if ((state().activeDevice || {}).id === id) return "ok";
      }
      const other = (state().activeDevice || {}).name || "the other device";
      throw new Error(dev.isLocal
        ? "Spotify did not move the music to this computer: it still plays on " + other + ". Turn Spotify off there and try again."
        : "Spotify did not move the music to " + (dev.name || "that device") + ": it still plays on " + other + ". A free account cannot move the music to another device; that needs Premium.");
    },
    // Spotify's own play history, as its queue panel's "Recently played" tab shows it.
    async recent() {
      const r = await Spicetify.Platform.PlayHistoryAPI.getContents({ limit: 50, offset: 0 });
      return (r.items || []).filter((x) => x.uri && (x.type === "track" || x.type === "episode")).slice(0, 50).map(fromPlatformTrack);
    },
    queue() {
      const Q = Spicetify.Queue || {};
      return (Q.nextTracks || []).filter((t) => t.contextTrack?.metadata?.hidden !== "true" && t.provider !== "autoplay").slice(0, 40).map((t, i) => {
        const m = t.contextTrack?.metadata || {};
        return { uri: t.contextTrack?.uri || "", uid: t.contextTrack?.uid || "", name: m.title || "", artists: [{ name: m.artist_name || "", uri: m.artist_uri || "" }], album: { name: m.album_title || "", uri: m.album_uri || "" }, ms: parseInt(m.duration || "0") || 0, img: img(m.image_url || ""), added: t.provider || "", idx: i, playable: true, explicit: false };
      }).filter((t) => t.uri && !t.uri.startsWith("spotify:delimiter"));
    },
    // A link is a request to Spotify's normal player, not a bypass for ads, plans or regions.
    async playShared(id) {
      if (typeof id !== "string" || id.length !== 22 || !/^[0-9A-Za-z]+$/.test(id)) throw Error("Invalid track");
      const P = Spicetify.Player, item = P.data?.item;
      if (item?.type === "ad" || item?.uri?.startsWith("spotify:ad:") || item?.metadata?.is_advertisement === "true" || P.data?.isAd) return "ad";
      if (typeof P.playUri === "function") await P.playUri("spotify:track:" + id);
      else if (Spicetify.Platform.PlayerAPI?.play) await Spicetify.Platform.PlayerAPI.play({ uri: "spotify:track:" + id }, {featureIdentifier:"tonebox"}, {});
      else throw Error("Player unavailable");
      return "accepted";
    },
    async play(ctx, uri, uid, idx) {
      const PA = Spicetify.Platform.PlayerAPI;
      if (ctx && PA?.play) {
        const skip = uri ? { skipTo: { uri, uid: uid || undefined, index: idx >= 0 ? idx : undefined } } : {};
        await PA.play({ uri: ctx }, { featureIdentifier: "tonebox" }, skip);
      } else {
        await Spicetify.Player.playUri(uri || ctx);
      }
      return true;
    },
    async cmd(name, arg) {
      const P = Spicetify.Player;
      switch (name) {
        case "toggle": P.togglePlay(); break;
        // An explicit pause, so a sleep timer can never start music that was already stopped.
        case "pause": P.pause(); break;
        case "next": P.next(); break;
        case "prev": P.back(); break;
        // Spotify's own page does not let an ad be scrubbed or skipped; neither does Tonebox, so a
        // seek that arrives while an ad plays is refused here instead of shortening the ad.
        case "seek":
          if (P.data?.item?.metadata?.is_advertisement === "true") throw new Error("an ad cannot be skipped");
          P.seek(arg);
          break;
        case "volume": P.setVolume(arg); break;
        case "shuffle": P.toggleShuffle(); break;
        case "repeat": P.toggleRepeat(); break;
        case "heart": P.toggleHeart(); break;
        case "queue": await Spicetify.addToQueue([{ uri: arg }]); break;
        // Put a song right after the one that plays, ahead of the rest of the queue.
        case "playNext": {
          const Q = Spicetify.Platform.PlayerAPI._queue;
          const next = (Spicetify.Queue?.nextTracks || []).find((t) => !t.removed);
          if (next) await Q.insertIntoQueue([{ uri: arg }], { before: next }, {});
          else await Spicetify.addToQueue([{ uri: arg }]);
          return "ok";
        }
        // Take one song out of the queue (what Spotify's own "Remove from queue" does).
        case "queueRemove": {
          await Spicetify.Platform.PlayerAPI._queue.removeFromQueue([{ uri: arg.uri, uid: arg.uid || "" }]);
          return "removed";
        }
        // Empty the upcoming queue. Prefer Spotify's own clearQueue; fall back to removing the
        // visible upcoming items one batch at a time.
        case "queueClear": {
          const PA = Spicetify.Platform.PlayerAPI;
          if (PA && typeof PA.clearQueue === "function") {
            await PA.clearQueue();
            return "cleared";
          }
          const Q = PA && PA._queue;
          if (!Q || typeof Q.removeFromQueue !== "function") throw new Error("Clearing the queue is not available in this Spotify version");
          const next = (Spicetify.Queue?.nextTracks || [])
            .filter((t) => !t.removed && t.contextTrack && t.contextTrack.uri && !t.contextTrack.uri.startsWith("spotify:delimiter"))
            .map((t) => ({ uri: t.contextTrack.uri, uid: t.contextTrack.uid || "" }));
          if (next.length) await Q.removeFromQueue(next);
          return "cleared";
        }
        // Move one row in the queue. The UI sends the complete requested order; find the single
        // moved row and move its raw context track with Spotify's own queue methods.
        case "queueReorder": {
          const PA = Spicetify.Platform.PlayerAPI;
          const Q = PA && PA._queue;
          if (!Q || typeof Q.removeFromQueue !== "function" || typeof Q.insertIntoQueue !== "function") {
            throw new Error("Reordering the queue is not available in this Spotify version");
          }
          const items = Array.isArray(arg?.items) ? arg.items : [];
          const key = (uri, uid) => (uid || "") + "|" + (uri || "");
          const rawAll = (Spicetify.Queue?.nextTracks || []).filter((t) => !t.removed && t.contextTrack && t.contextTrack.uri && !t.contextTrack.uri.startsWith("spotify:delimiter"));
          const visible = rawAll.filter((t) => t.contextTrack.metadata?.hidden !== "true" && t.provider !== "autoplay");
          const current = visible.slice(0, items.length);
          const curKeys = current.map((t) => key(t.contextTrack.uri, t.contextTrack.uid));
          const wantKeys = items.map((x) => key(x.uri, x.uid));
          const movedOrder = (a, b) => {
            const arr = curKeys.slice();
            const [it] = arr.splice(a, 1);
            arr.splice(b, 0, it);
            return arr;
          };
          const sameOrder = (arr) => arr.length === wantKeys.length && arr.every((k, i) => k === wantKeys[i]);
          let from = -1;
          let to = -1;
          let p = 0;
          while (p < curKeys.length && p < wantKeys.length && curKeys[p] === wantKeys[p]) p++;
          if (p < curKeys.length && p < wantKeys.length) {
            const aTo = wantKeys.indexOf(curKeys[p]);
            if (aTo >= 0 && sameOrder(movedOrder(p, aTo))) { from = p; to = aTo; }
            else {
              const bFrom = curKeys.indexOf(wantKeys[p]);
              if (bFrom >= 0 && sameOrder(movedOrder(bFrom, p))) { from = bFrom; to = p; }
            }
          }
          if (from < 0 || to < 0 || from === to) return "unchanged";
          const sourceRaw = current[from] || visible[from];
          const moved = sourceRaw.contextTrack;
          await Q.removeFromQueue([{ uri: moved.uri, uid: moved.uid || "" }]);
          const after = rawAll.filter((t) => t !== sourceRaw);
          let anchor = null;
          if (to <= 0) anchor = after[0] || null;
          else {
            const prev = items[to - 1];
            const prevIdx = after.findIndex((t) => key(t.contextTrack.uri, t.contextTrack.uid) === key(prev.uri, prev.uid));
            anchor = prevIdx >= 0 ? (after[prevIdx + 1] || null) : (after[0] || null);
          }
          if (anchor) await Q.insertIntoQueue([moved], { before: anchor }, {});
          else await Spicetify.addToQueue([{ uri: moved.uri }]);
          return "reordered";
        }
        case "renamePlaylist": {
          const name = String(arg.name || "").trim();
          if (!name) throw new Error("A playlist needs a name");
          await Spicetify.Platform.PlaylistAPI.updateDetails(arg.uri, { name });
          return "renamed";
        }
        // Replace the cover of one of the person's own playlists through Spotify's own image
        // service and the same updateDetails call its edit dialog uses.
        case "uploadPlaylistImage": {
          const uri = String(arg?.uri || "");
          if (!uri.startsWith("spotify:playlist:")) throw new Error("that is not a playlist");
          const b64 = typeof arg?.image === "string" ? arg.image : "";
          if (!b64 || b64.length > 400000 || !/^[A-Za-z0-9+/]+={0,2}$/.test(b64)) {
            throw new Error("the image data is not valid");
          }
          let bytes;
          try { bytes = Uint8Array.from(atob(b64), c => c.charCodeAt(0)); } catch (_) { throw new Error("the image data is not valid"); }
          if (!bytes.length) throw new Error("the image is empty");
          const {api} = await playlistWriteTarget(uri, ["uploadImage", "updateDetails"]);
          let token;
          try {
            token = await api.uploadImage(new Blob([bytes], { type: "image/jpeg" }));
          } catch (e) {
            throw new Error(imageFailure(e, "image upload"));
          }
          if (!token) throw new Error("Spotify did not accept the image");
          try {
            await api.updateDetails(uri, { imageUploadToken: token });
          } catch (e) {
            throw new Error(imageFailure(e, "playlist image change"));
          }
          return "updated";
        }
        // Clear a custom playlist photo through the same updateDetails call Spotify's own
        // Remove image option uses: a null imageUploadToken clears the picture attribute.
        case "removePlaylistImage": {
          const uri = String(arg?.uri || "");
          if (!uri.startsWith("spotify:playlist:")) throw new Error("that is not a playlist");
          const {api} = await playlistWriteTarget(uri, ["updateDetails"]);
          try {
            await api.updateDetails(uri, { imageUploadToken: null });
          } catch (e) {
            throw new Error(imageFailure(e, "playlist image removal"));
          }
          return "removed";
        }
        // Save playlist name, description and/or public/private state in one dialog action.
        case "editPlaylistDetails": {
          const uri = String(arg?.uri || "");
          if (!uri.startsWith("spotify:playlist:")) throw new Error("that is not a playlist");
          const wantPublish = typeof arg?.published === "boolean";
          const {api, root} = await playlistWriteTarget(
            uri, ["updateDetails"], wantPublish ? ["setPublishedState"] : [], "this Spotify version cannot edit playlist details",
            "you can only change the details of a playlist you own"
          );
          const details = {};
          if (typeof arg?.name === "string") {
            const name = arg.name.trim();
            if (!name) throw new Error("A playlist needs a name");
            details.name = name;
          }
          if (typeof arg?.description === "string") details.description = arg.description.trim();
          if (Object.keys(details).length) {
            try {
              await api.updateDetails(uri, details);
            } catch (e) {
              throw new Error(imageFailure(e, "playlist details change"));
            }
          }
          if (wantPublish) {
            try {
              await root.setPublishedState(uri, arg.published);
            } catch (e) {
              throw new Error(imageFailure(e, "playlist visibility change"));
            }
          }
          return "updated";
        }
        case "deletePlaylist": {
          await Spicetify.Platform.RootlistAPI.remove([{ uri: arg }]);
          return "deleted";
        }
        case "notify": Spicetify.showNotification(arg); break;
        // Playlist and library edits go through Spotify's own services, like its own menus do.
        case "addTo": {
          // Like Spotify, say so first when a song is already in the playlist.
          if (arg.check) {
            const c = await Spicetify.Platform.PlaylistAPI.getContents(arg.playlist, { limit: 10000 });
            const have = new Set((c.items || []).map((i) => i.uri));
            const dup = arg.uris.filter((u) => have.has(u));
            if (dup.length) return { dup };
          }
          await Spicetify.Platform.PlaylistAPI.add(arg.playlist, arg.uris, { after: "end" });
          return "added";
        }
        case "removeFrom": {
          await Spicetify.Platform.PlaylistAPI.remove(arg.playlist, [{ uri: arg.uri, uid: arg.uid }]);
          return "removed";
        }
        // Save to / remove from Your Library (tracks land in Liked Songs; albums, artists and
        // playlists in the sidebar), with the item's uri as the argument. This only changes
        // library membership: a playlist and its songs are never deleted, and an own playlist
        // taken out of the library can be saved back with libAdd.
        case "libAdd": await Spicetify.Platform.LibraryAPI.add({ uris: [arg] }); return "saved";
        case "libRemove": await Spicetify.Platform.LibraryAPI.remove({ uris: [arg] }); return "removed";
        case "newPlaylist": {
          const uri = await Spicetify.Platform.RootlistAPI.createPlaylist(arg.name, { before: "start" });
          if (!uri) throw new Error("could not create the playlist");
          if (arg.uris?.length) await Spicetify.Platform.PlaylistAPI.add(uri, arg.uris, { after: "end" });
          return uri;
        }
        // Make a copy of a playlist (name plus " (copy)") with its tracks, in chunks Spotify accepts.
        case "duplicatePlaylist": {
          const src = arg.uri;
          const [m, c] = await Promise.all([
            Spicetify.Platform.PlaylistAPI.getMetadata(src).catch(() => ({})),
            Spicetify.Platform.PlaylistAPI.getContents(src, { limit: 10000 }),
          ]);
          const base = String(m.name || arg.name || "Playlist").trim() || "Playlist";
          const uri = await Spicetify.Platform.RootlistAPI.createPlaylist(base + " (copy)", { before: "start" });
          if (!uri) throw new Error("could not create the playlist");
          const uris = (c.items || []).map((i) => i.uri).filter((u) => u && u.startsWith("spotify:"));
          for (let i = 0; i < uris.length; i += 100) {
            await Spicetify.Platform.PlaylistAPI.add(uri, uris.slice(i, i + 100), { after: "end" });
          }
          return uri;
        }
      }
      return true;
    },
  };
  return api;
})();
