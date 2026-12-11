// Helper installed into the running Spotify page (through its debugging port).
// It only reads Spotify's own state and calls Spotify's own player functions,
// so Spotify's engine keeps doing the streaming, the ads and the rules.
window.__tonebox = (() => {
  const V = 12;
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
        product,
        spotify: Spicetify.Platform.version || "",
        spicetify: Spicetify.Config?.version || "",
        theme: Spicetify.Config?.current_theme || "",
        scheme: Spicetify.Config?.color_scheme || "",
        extensions: Spicetify.Config?.extensions || [],
        apps: Spicetify.Config?.custom_apps || [],
      };
    },
    state() {
      const P = Spicetify.Player;
      const d = P.data || {};
      const it = d.item || {};
      const md = it.metadata || {};
      const r = d.restrictions || {};
      return {
        playing: !!P.isPlaying(),
        pos: P.getProgress() || 0,
        dur: P.getDuration() || 0,
        vol: P.getVolume() ?? 0,
        shuffle: !!P.getShuffle(),
        repeat: P.getRepeat() || 0,
        heart: !!P.getHeart(),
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
    async library() {
      const L = await Spicetify.Platform.LibraryAPI.getContents({ limit: 300, offset: 0 });
      return (L.items || []).map((x) => ({
        type: x.type,
        uri: x.uri,
        name: x.name || "",
        sub: (typeLabel[x.type] || x.type) + (x.owner?.name ? " • " + x.owner.name : x.artists?.[0]?.name ? " • " + x.artists[0].name : x.publisher?.name ? " • " + x.publisher.name : ""),
        img: firstImg(x.images),
        pinned: !!x.pinned,
        edit: !!x.canAddTo,
        own: !!x.isOwnedBySelf,
      }));
    },
    async liked() {
      const r = await Spicetify.Platform.LibraryAPI.getTracks({ limit: 1000, offset: 0 });
      return { name: "Liked Songs", sub: "Playlist", owner: "", img: "", ctx: "spotify:collection:tracks", tracks: (r.items || []).map(fromPlatformTrack) };
    },
    async playlist(uri) {
      const [m, c] = await Promise.all([
        Spicetify.Platform.PlaylistAPI.getMetadata(uri).catch(() => ({})),
        Spicetify.Platform.PlaylistAPI.getContents(uri, { limit: 1000 }),
      ]);
      return { name: m.name || "", sub: "Playlist", desc: m.description || "", owner: m.owner?.displayName || m.owner?.name || "", img: firstImg(m.images), ctx: uri, tracks: (c.items || []).map(fromPlatformTrack) };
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
        if (!T || !T.pullToLocalDevice) throw new Error("Deze Spotify kan de bron niet naar deze computer verplaatsen. Start Spotify op deze computer en kies het nummer hier.");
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
      const other = (state().activeDevice || {}).name || "het andere apparaat";
      throw new Error(dev.isLocal
        ? "Spotify heeft de muziek niet naar deze computer verplaatst: die speelt nog op " + other + ". Zet Spotify daar uit en probeer het opnieuw."
        : "Spotify heeft de muziek niet naar " + (dev.name || "dat apparaat") + " verplaatst: die speelt nog op " + other + ". Een gratis account kan de muziek niet naar een ander apparaat verplaatsen; daarvoor is Premium nodig.");
    },
    // Spotify's own play history, as its queue panel's "Recently played" tab shows it.
    async recent() {
      const r = await Spicetify.Platform.PlayHistoryAPI.getContents({ limit: 50, offset: 0 });
      return (r.items || []).filter((x) => x.uri && (x.type === "track" || x.type === "episode")).slice(0, 50).map(fromPlatformTrack);
    },
    queue() {
      const Q = Spicetify.Queue || {};
      return (Q.nextTracks || []).filter((t) => t.contextTrack?.metadata?.hidden !== "true" && t.provider !== "autoplay" || true).slice(0, 40).map((t, i) => {
        const m = t.contextTrack?.metadata || {};
        return { uri: t.contextTrack?.uri || "", uid: t.contextTrack?.uid || "", name: m.title || "", artists: [{ name: m.artist_name || "", uri: m.artist_uri || "" }], album: { name: m.album_title || "", uri: m.album_uri || "" }, ms: parseInt(m.duration || "0") || 0, img: img(m.image_url || ""), added: t.provider || "", idx: i, playable: true, explicit: false };
      }).filter((t) => t.uri && !t.uri.startsWith("spotify:delimiter"));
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
        case "next": P.next(); break;
        case "prev": P.back(); break;
        case "seek": P.seek(arg); break;
        case "volume": P.setVolume(arg); break;
        case "shuffle": P.toggleShuffle(); break;
        case "repeat": P.toggleRepeat(); break;
        case "heart": P.toggleHeart(); break;
        case "queue": await Spicetify.addToQueue([{ uri: arg }]); break;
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
        // playlists in the sidebar), with the item's uri as the argument.
        case "libAdd": await Spicetify.Platform.LibraryAPI.add({ uris: [arg] }); return "saved";
        case "libRemove": await Spicetify.Platform.LibraryAPI.remove({ uris: [arg] }); return "removed";
        case "newPlaylist": {
          const uri = await Spicetify.Platform.RootlistAPI.createPlaylist(arg.name, { before: "start" });
          if (!uri) throw new Error("could not create the playlist");
          if (arg.uris?.length) await Spicetify.Platform.PlaylistAPI.add(uri, arg.uris, { after: "end" });
          return uri;
        }
      }
      return true;
    },
  };
  return api;
})();
