/* Hbook preview harness: static screens at 390x844 for design review. */
(() => {
  const THEMES = [
    { id: "ivory", name: "Ivory" },
    { id: "white", name: "White" },
    { id: "night", name: "Night" },
    { id: "moss", name: "Moss" },
    { id: "rose", name: "Rose" },
    { id: "petrol", name: "Petrol" },
  ];

  const BOOK = {
    title: "The Quiet Hour",
    author: "Elena Marsh",
    chapters: [
      "The Quiet Hour",
      "A Room of Paper",
      "Notes in the Margin",
      "The Long Afternoon",
      "What We Keep",
      "Maps of Attention",
      "Small Rituals",
      "The Last Light",
    ],
  };

  const RTL_BOOK = {
    title: "کتاب آرامش",
    author: "مینا فرید",
    chapter: "فصل یکم از هشت · ساعت آرام",
  };

  const PARAGRAPHS = [
    "There is a particular kind of silence that belongs to a room with a book in it. It is not empty silence. It is made of small things: the turn of a page, the far-off sound of rain against glass, the slow arrangement of thoughts into a shape that can finally be held.",
    "We read to remember that the world is larger than our first impression of it. A sentence written a hundred years ago can still arrive with the surprise of a letter addressed to us alone, and for a moment the distance between then and now grows thin.",
    "The habit of reading is built out of ordinary hours. Ten minutes before sleep. A page while the kettle boils. A paragraph read twice because the first time we were only passing through. None of it looks like devotion from the outside.",
    "Still, something accumulates. We begin to notice the rhythm beneath an argument, the hesitation inside a character, the way a writer places one word beside another and changes the temperature of a whole page.",
    "A quiet hour is not an escape from life. It is a way of standing close enough to life to hear it clearly. The book does not ask us to leave anything behind. It simply makes a little room for attention.",
    "When we close the cover, the room is the same and we are not. That is the modest miracle of reading: no noise, no ceremony, only a shift in the light by which we see.",
  ];

  const RTL_PARAGRAPHS = [
    "سکوتِ اتاقی که در آن کتابی باز است، سکوتی خالی نیست. از چیزهای کوچک ساخته شده است: ورق خوردن کاغذ، صدای دور باران، و آرام‌آرام شکل گرفتن اندیشه‌هایی که می‌توان آن‌ها را در دست گرفت.",
    "می‌خوانیم تا به یاد بیاوریم که جهان از نخستین نگاه ما بزرگ‌تر است. جمله‌ای که صد سال پیش نوشته شده، هنوز با شگفتی نامه‌ای می‌رسد که تنها به نام ما نوشته‌اند.",
    "عادتِ خواندن از ساعت‌های ساده ساخته می‌شود. ده دقیقه پیش از خواب، یک صفحه تا جوشیدن آب، پاراگرافی که دو بار می‌خوانیم چون بار اول فقط از کنارش گذشته‌ایم.",
    "با این حال چیزی انباشته می‌شود. کم‌کم ریتمِ پنهانِ استدلال را می‌شناسیم و جای یک کلمه در کنار کلمه‌ای دیگر، دمای کل صفحه را تغییر می‌دهد.",
  ];

  const ICON_PATHS = {
    back: '<path d="M15 5l-7 7 7 7"/>',
    next: '<path d="M9 5l7 7-7 7"/>',
    more: '<circle cx="5" cy="12" r="1.6" fill="currentColor" stroke="none"/><circle cx="12" cy="12" r="1.6" fill="currentColor" stroke="none"/><circle cx="19" cy="12" r="1.6" fill="currentColor" stroke="none"/>',
    close: '<path d="M6 6l12 12M18 6L6 18"/>',
    contents: '<path d="M9 6h11M9 12h11M9 18h11"/><path d="M4 6h.01M4 12h.01M4 18h.01" stroke-width="2.6"/>',
    note: '<path d="M5 19l1.1-4.4L16.6 4a2.1 2.1 0 013 3L9.1 17.4 5 19z"/><path d="M14.6 6l3 3"/>',
    highlight: '<path d="M14 4l6 6-8.5 8.5H7L4 20l1-5L14 4z"/><path d="M11 7l6 6"/>',
    copy: '<rect x="9" y="9" width="11" height="11" rx="2"/><path d="M5 15V6a2 2 0 012-2h9"/>',
    quote: '<path d="M10 7H5v6h4v1.2c0 1.6-1 2.7-3 3.3v2c3.5-.7 5.5-3.2 5.5-6.8V7z" fill="currentColor" stroke="none"/><path d="M19 7h-5v6h4v1.2c0 1.6-1 2.7-3 3.3v2c3.5-.7 5.5-3.2 5.5-6.8V7z" fill="currentColor" stroke="none"/>',
    book: '<path d="M12 6.5C10 5 7 4.5 4 5v13c3-.5 6 0 8 1.5 2-1.5 5-2 8-1.5V5c-3-.5-6 0-8 1.5z"/><path d="M12 6.5v13"/>',
    check: '<path d="M5 12.5l4.5 4.5L19 7.5"/>',
    share: '<path d="M12 4v11"/><path d="M8 8l4-4 4 4"/><path d="M5 13v5a2 2 0 002 2h10a2 2 0 002-2v-5"/>',
    open: '<path d="M4 7a2 2 0 012-2h4l2 2h6a2 2 0 012 2v8a2 2 0 01-2 2H6a2 2 0 01-2-2V7z"/><path d="M12 11v5M9.5 13.5L12 11l2.5 2.5"/>',
    plus: '<path d="M12 5v14M5 12h14"/>',
    minus: '<path d="M5 12h14"/>',
    alert: '<circle cx="12" cy="12" r="9"/><path d="M12 7.5v5.5"/><circle cx="12" cy="16.5" r=".9" fill="currentColor" stroke="none"/>',
    bookmark: '<path d="M6 4h12v16l-6-4-6 4V4z"/>',
  };

  function icon(name, cls = "") {
    return `<svg class="${cls}" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${ICON_PATHS[name]}</svg>`;
  }

  function statusbar() {
    return `<div class="statusbar" aria-hidden="true">
      <span class="clock">9:41</span>
      <span class="sysicons">
        <svg width="15" height="11" viewBox="0 0 15 11"><rect x="0" y="7" width="2.5" height="4" rx=".7" fill="currentColor"/><rect x="4.1" y="4.8" width="2.5" height="6.2" rx=".7" fill="currentColor"/><rect x="8.2" y="2.4" width="2.5" height="8.6" rx=".7" fill="currentColor"/><rect x="12.3" y="0" width="2.5" height="11" rx=".7" fill="currentColor"/></svg>
        <svg width="15" height="11" viewBox="0 0 15 11"><path d="M1 3.6a9.3 9.3 0 0113 0M3.6 6.1a5.8 5.8 0 017.8 0M6.1 8.5a2.2 2.2 0 012.8 0" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"/><circle cx="7.5" cy="10.1" r="1" fill="currentColor"/></svg>
        <svg width="23" height="11" viewBox="0 0 23 11"><rect x=".7" y=".7" width="19" height="9.6" rx="2.4" fill="none" stroke="currentColor" stroke-width="1.2"/><rect x="2.6" y="2.6" width="15" height="5.8" rx="1.1" fill="currentColor"/><path d="M21 4.2v2.6a1.7 1.7 0 000-2.6z" fill="currentColor"/></svg>
      </span>
    </div>`;
  }

  function themeTiles(activeId) {
    return `<div class="theme-grid">${THEMES.map((t) => `
      <button class="theme-tile" data-theme="${t.id}" type="button" ${t.id === activeId ? 'data-selected="true" aria-pressed="true"' : 'aria-pressed="false"'}>
        ${t.id === activeId ? icon("check", "tick") : ""}
        <span class="swatch"></span>
        <span class="tname">${t.name}</span>
      </button>`).join("")}</div>`;
  }

  function homeScreen(state) {
    const hasBook = state === "book";
    const loading = state === "loading";
    const library = hasBook
      ? `<button class="book-row" type="button" aria-label="Continue reading ${BOOK.title}">
          <span class="book-cover" aria-hidden="true">Q</span>
          <span class="book-meta">
            <h3>${BOOK.title}</h3>
            <div class="author">${BOOK.author}</div>
            <div class="progress">Chapter 2 of 8</div>
          </span>
          ${icon("next")}
        </button>
        <button class="btn-text import-link" type="button">${icon("open")}<span>Import another EPUB</span></button>`
      : `<div class="empty-state">
          <div class="empty-icon">${icon("book")}</div>
          <h2>No book open yet.</h2>
          <p>Import an EPUB from this device to begin reading.</p>
          <button class="btn-primary" type="button" ${loading ? "disabled" : ""}>
            ${loading ? '<span class="spinner" aria-hidden="true"></span><span>Opening…</span>' : `${icon("open")}<span>Open an EPUB</span>`}
          </button>
          ${loading ? '<p class="loading-note" role="status">Preparing your book…</p>' : ""}
        </div>`;
    return `<div class="screen home">
      <div class="home-scroll">
        <div class="overline">Hbook</div>
        <h1 class="hero">A quiet place<br>for reading.</h1>
        <p class="lede">Your books stay on this device. Notes and reading position are saved locally.</p>
        <div class="rule"></div>
        <div class="section-head"><span>Library</span><span class="count">${hasBook ? "1 book" : "0 books"}</span></div>
        ${library}
      </div>
      <div class="home-footer">EPUB only · Nothing leaves this device</div>
    </div>`;
  }

  function chapterHTML(rtl, selected) {
    const paras = rtl ? RTL_PARAGRAPHS : PARAGRAPHS;
    const title = rtl ? "ساعت آرام" : "The Quiet Hour";
    const kicker = rtl ? "فصل یکم" : "Chapter One";
    const body = paras.map((p, i) => {
      if (selected && i === 0) {
        const words = p.split(" ");
        const marked = words.slice(0, 22).join(" ");
        const rest = words.slice(22).join(" ");
        return `<p><mark style="background:var(--hb-selection);color:var(--hb-fg);border-radius:2px">${marked}</mark>${rest ? " " + rest : ""}</p>`;
      }
      return `<p>${p}</p>`;
    }).join("");
    return `<div class="chapter ${rtl ? "rtl" : ""}" ${rtl ? 'dir="rtl" lang="fa"' : 'lang="en"'}>
      <div class="kicker">${kicker}</div>
      <h1>${title}</h1>
      ${body}
    </div>`;
  }

  function readerTop(rtl) {
    const title = rtl ? RTL_BOOK.title : BOOK.title;
    const chapter = rtl ? RTL_BOOK.chapter : "Chapter 1 of 8 · The Quiet Hour";
    return `<header class="reader-top">
      <button class="icon-btn" type="button" aria-label="Back to library">${icon("back")}</button>
      <div class="reader-meta">
        <div class="reader-title">${title}</div>
        <div class="reader-chapter">${chapter}</div>
      </div>
      <button class="icon-btn" type="button" aria-label="More options">${icon("more")}</button>
    </header>`;
  }

  function readerBottom() {
    return `<nav class="reader-bottom" aria-label="Reader controls">
      <button class="bar-item" type="button" disabled aria-label="Previous chapter">${icon("back")}<span class="label">Prev</span></button>
      <button class="bar-item" type="button">${icon("contents")}<span class="label">Contents</span></button>
      <button class="bar-item" type="button"><span class="aa" aria-hidden="true">Aa</span><span class="label">Appearance</span></button>
      <button class="bar-item" type="button">${icon("note")}<span class="label">Notes</span></button>
      <button class="bar-item" type="button" aria-label="Next chapter">${icon("next")}<span class="label">Next</span></button>
    </nav>`;
  }

  function readerScreen(opts = {}) {
    const rtl = !!opts.rtl;
    const chromeHidden = !!opts.chromeHidden;
    const selected = !!opts.selected;
    return `<div class="screen">
      <div class="reader ${chromeHidden ? "chrome-hidden" : ""}">
        <div class="reader-paper">${chapterHTML(rtl, selected)}</div>
        ${readerTop(rtl)}
        ${readerBottom()}
      </div>
    </div>`;
  }

  function closeBtn(label = "Close") {
    return `<button class="icon-btn" type="button" aria-label="${label}">${icon("close")}</button>`;
  }

  function sheet({ title, sub, body, foot, headless = false }) {
    const head = headless
      ? `<div class="sheet-head"><span></span>${closeBtn()}</div>`
      : `<div class="sheet-head">
          <div>
            <h2 class="sheet-title">${title}</h2>
            ${sub ? `<div class="sheet-sub">${sub}</div>` : ""}
          </div>
          ${closeBtn()}
        </div>`;
    return `<section class="sheet" role="dialog" aria-modal="true" aria-label="${title || "Dialog"}">
      <div class="sheet-grab" aria-hidden="true"></div>
      ${head}
      <div class="sheet-body">${body}</div>
      ${foot ? `<div class="sheet-foot">${foot}</div>` : ""}
    </section>`;
  }

  function overlay(html) {
    return `<div class="overlay"><div class="scrim"></div>${html}</div>`;
  }

  function contentsSheet() {
    const rows = BOOK.chapters.map((ch, i) => `
      <button class="list-row ${i === 0 ? "active" : ""}" type="button" ${i === 0 ? 'aria-current="true"' : ""}>
        <span class="chapter-no">${String(i + 1).padStart(2, "0")}</span>
        <span class="chapter-title">${ch}</span>
        ${i === 0 ? icon("check", "tick") : ""}
      </button>`).join("");
    return sheet({
      title: "Contents",
      sub: `${BOOK.title} · ${BOOK.author}`,
      body: `<div class="sheet-list">${rows}</div>`,
    });
  }

  function notesSheet(empty) {
    if (empty) {
      return sheet({
        title: "Notes & highlights",
        sub: BOOK.title,
        body: `<div class="sheet-empty">
          <div class="icon-wrap">${icon("bookmark")}</div>
          <h3>Nothing saved yet.</h3>
          <p>Highlight a passage or add a note while reading and it will appear here.</p>
        </div>`,
      });
    }
    const marks = [
      { type: "Highlight", quote: "A sentence written a hundred years ago can still arrive with the surprise of a letter addressed to us alone." },
      { type: "Note", quote: "There is a particular kind of silence that belongs to a room with a book in it.", note: "Return to this page — the idea of silence as a made thing, not an absence." },
      { type: "Highlight", quote: "The habit of reading is built out of ordinary hours." },
      { type: "Quote", quote: "Reading is not a way to leave the world, but a quieter way to return to it." },
    ];
    const rows = marks.map((m) => `
      <div class="mark-row">
        <div class="mark-meta"><span class="chip">${m.type}</span></div>
        <div class="mark-quote">${m.quote}</div>
        ${m.note ? `<div class="mark-note">${m.note}</div>` : ""}
      </div>`).join("");
    return sheet({ title: "Notes & highlights", sub: `${BOOK.title} · 4 saved`, body: rows });
  }

  function appearanceSheet(activeTheme) {
    const body = `
      <div class="section-label">Paper</div>
      ${themeTiles(activeTheme)}
      <div class="preview-card" data-theme="${activeTheme}">
        <div class="preview-kicker">Chapter One</div>
        <p class="preview-text">A quiet place for reading, made of paper and attention.</p>
      </div>
      <div class="setting-row">
        <span class="setting-label">Text size</span>
        <div class="stepper">
          <button class="step-btn" type="button" aria-label="Decrease text size">${icon("minus")}</button>
          <span class="step-value" aria-live="polite">19</span>
          <button class="step-btn" type="button" aria-label="Increase text size">${icon("plus")}</button>
        </div>
      </div>
      <div class="setting-row">
        <span class="setting-label">Line spacing</span>
        <div class="segmented" role="group" aria-label="Line spacing">
          <button class="seg-btn" type="button" aria-pressed="false">1.5</button>
          <button class="seg-btn" type="button" data-selected="true" aria-pressed="true">1.6</button>
          <button class="seg-btn" type="button" aria-pressed="false">1.7</button>
        </div>
      </div>`;
    return sheet({
      title: "Appearance",
      sub: BOOK.title,
      body,
      foot: `<button class="btn-primary" type="button">Apply</button>`,
    });
  }

  function selectionSheet(rtl) {
    const passage = rtl
      ? "سکوتِ اتاقی که در آن کتابی باز است، سکوتی خالی نیست."
      : "A sentence written a hundred years ago can still arrive with the surprise of a letter addressed to us alone.";
    const actions = [
      ["note", "Add note"],
      ["highlight", "Highlight"],
      ["copy", "Copy"],
      ["quote", "Create quote card"],
    ].map(([ic, label]) => `<button class="action-row" type="button">${icon(ic)}<span>${label}</span></button>`).join("");
    return sheet({
      title: "Selection",
      body: `<div class="passage ${rtl ? "rtl" : ""}" ${rtl ? 'dir="rtl" lang="fa"' : ""}>${passage}</div>${actions}`,
    });
  }

  function noteDialog(rtl) {
    const passage = rtl
      ? "سکوتِ اتاقی که در آن کتابی باز است، سکوتی خالی نیست."
      : "A sentence written a hundred years ago can still arrive with the surprise of a letter addressed to us alone.";
    return sheet({
      title: "Add note",
      body: `<div class="passage ${rtl ? "rtl" : ""}" ${rtl ? 'dir="rtl" lang="fa"' : ""}>${passage}</div>
        <textarea class="note-input" rows="4" placeholder="Write a note…" aria-label="Note"></textarea>`,
      foot: `<div class="sheet-actions">
        <button class="btn-secondary" type="button">Cancel</button>
        <button class="btn-primary" type="button">Save note</button>
      </div>`,
    });
  }

  function menuSheet() {
    const rows = [
      ["quote", "Create quote card"],
      ["book", "Back to library"],
    ].map(([ic, label]) => `<button class="action-row" type="button">${icon(ic)}<span>${label}</span></button>`).join("");
    return sheet({ title: "More", sub: BOOK.title, body: rows });
  }

  function quoteCard(rtl) {
    const text = rtl
      ? "کتاب، پنجره‌ای آرام است به جهانی که در آن، هر واژه فرصتی برای مکث است."
      : "Reading is not a way to leave the world, but a quieter way to return to it.";
    const title = rtl ? RTL_BOOK.title : BOOK.title;
    const author = rtl ? RTL_BOOK.author : "Elena Marsh";
    return `<div class="qc ${rtl ? "rtl" : ""}" ${rtl ? 'dir="rtl" lang="fa"' : ""}>
      <div class="qc-top">
        <span class="qc-rule" aria-hidden="true"></span>
        <span class="qc-brand">Hbook</span>
      </div>
      <div class="qc-body"><p class="qc-text">${text}</p></div>
      <div class="qc-foot">
        <span class="qc-att-rule" aria-hidden="true"></span>
        <span class="qc-title">${title}</span>
        <span class="qc-author">${author}</span>
      </div>
    </div>`;
  }

  function quoteSheet(rtl) {
    return sheet({
      title: "Quote card",
      sub: rtl ? RTL_BOOK.title : BOOK.title,
      body: `<div class="quote-frame">${quoteCard(rtl)}</div>
        <p class="quote-caption">1080 × 1080 · PNG</p>`,
      foot: `<button class="btn-primary" type="button">${icon("share")}<span>Share quote card</span></button>`,
    });
  }

  function errorSheet() {
    return sheet({
      headless: true,
      title: "Could not open book",
      body: `<div class="error-body">
        <div class="error-icon">${icon("alert")}</div>
        <h3>Could not open book</h3>
        <p>This file doesn’t look like a readable EPUB. Try another file.</p>
      </div>`,
      foot: `<button class="btn-primary" type="button">${icon("open")}<span>Choose another file</span></button>`,
    });
  }

  const OVERLAY_SCREENS = {
    contents: () => ({ base: readerScreen(), overlay: contentsSheet() }),
    appearance: (theme) => ({ base: readerScreen(), overlay: appearanceSheet(theme) }),
    notes: () => ({ base: readerScreen(), overlay: notesSheet(false) }),
    "notes-empty": () => ({ base: readerScreen(), overlay: notesSheet(true) }),
    selection: () => ({ base: readerScreen({ selected: true }), overlay: selectionSheet(false) }),
    "note-dialog": () => ({ base: readerScreen({ selected: true }), overlay: noteDialog(false) }),
    menu: () => ({ base: readerScreen(), overlay: menuSheet() }),
    "quote-preview": () => ({ base: readerScreen(), overlay: quoteSheet(false) }),
    "quote-rtl": () => ({ base: readerScreen({ rtl: true }), overlay: quoteSheet(true) }),
    error: () => ({ base: homeScreen("empty"), overlay: errorSheet() }),
  };

  const SCREEN_NAMES = [
    "library-empty", "library-book", "loading",
    "reader", "reader-immersive", "reader-rtl",
    "contents", "appearance", "notes", "notes-empty",
    "selection", "note-dialog", "menu",
    "quote-preview", "quote-rtl", "error",
  ];

  function show(screen = "reader", theme = "ivory") {
    const device = document.getElementById("device");
    device.dataset.theme = theme;
    let base;
    let overlayHtml = "";
    if (screen === "library-empty") base = homeScreen("empty");
    else if (screen === "library-book") base = homeScreen("book");
    else if (screen === "loading") base = homeScreen("loading");
    else if (screen === "reader") base = readerScreen();
    else if (screen === "reader-immersive") base = readerScreen({ chromeHidden: true });
    else if (screen === "reader-rtl") base = readerScreen({ rtl: true });
    else if (OVERLAY_SCREENS[screen]) {
      const out = OVERLAY_SCREENS[screen](theme);
      base = out.base;
      overlayHtml = overlay(out.overlay);
    } else {
      throw new Error("Unknown screen: " + screen);
    }
    device.innerHTML = statusbar() + base + overlayHtml + '<div class="homebar" aria-hidden="true"></div>';
    return { screen, theme };
  }

  function metrics() {
    const chapter = document.querySelector(".chapter");
    const out = {
      screen: window.HBPREVIEW_STATE || null,
      viewport: { width: window.innerWidth, height: window.innerHeight },
      device: document.getElementById("device").getBoundingClientRect().toJSON(),
      horizontalOverflow: document.documentElement.scrollWidth > document.documentElement.clientWidth,
    };
    if (chapter) {
      const cs = getComputedStyle(chapter);
      const p = chapter.querySelector("p");
      const pcs = p ? getComputedStyle(p) : cs;
      out.chapter = {
        rect: chapter.getBoundingClientRect().toJSON(),
        fontSize: cs.fontSize,
        lineHeight: cs.lineHeight,
        fontFamily: cs.fontFamily,
        maxWidth: cs.maxWidth,
        textAlign: cs.textAlign,
        direction: cs.direction,
      };
      out.paragraph = {
        width: p ? p.getBoundingClientRect().width : null,
        fontSize: pcs.fontSize,
        lineHeight: pcs.lineHeight,
      };
      // Approximate characters per full line by measuring the rendered line boxes of the first paragraph.
      if (p && p.getClientRects().length) {
        const range = document.createRange();
        const text = p.firstChild;
        if (text && text.nodeType === Node.TEXT_NODE) {
          const limit = Math.min(text.length, 400);
          let firstTop = null;
          let count = 0;
          for (let i = 0; i < limit; i++) {
            range.setStart(text, i);
            range.setEnd(text, i + 1);
            const r = range.getBoundingClientRect();
            if (firstTop === null) firstTop = r.top;
            else if (Math.abs(r.top - firstTop) > 1) break;
            count++;
          }
          out.firstLineChars = count;
          out.firstLine = text.textContent.slice(0, count);
        }
      }
    }
    const top = document.querySelector(".reader-top");
    const bottom = document.querySelector(".reader-bottom");
    if (top && bottom) {
      out.bars = {
        top: top.getBoundingClientRect().toJSON(),
        bottom: bottom.getBoundingClientRect().toJSON(),
      };
    }
    const sheet = document.querySelector(".sheet");
    if (sheet) {
      out.sheet = {
        rect: sheet.getBoundingClientRect().toJSON(),
        scrollHeight: sheet.querySelector(".sheet-body")?.scrollHeight,
        clientHeight: sheet.querySelector(".sheet-body")?.clientHeight,
      };
    }
    return out;
  }

  window.HBPreview = { show, metrics, SCREEN_NAMES, THEMES };
  window.HBPREVIEW_STATE = null;
  const origShow = show;
  window.HBPreview.show = function (screen, theme) {
    const state = origShow(screen, theme);
    window.HBPREVIEW_STATE = state;
    return state;
  };

  // Default render; querystring or hash by reading location.hash (e.g. #reader:ivory) or query.
  const params = new URLSearchParams(location.search);
  const hash = (location.hash || "").replace(/^#/, "");
  const hashParts = hash.split(":");
  window.HBPreview.show(
    params.get("screen") || hashParts[0] || "reader",
    params.get("theme") || hashParts[1] || "ivory"
  );
})();
