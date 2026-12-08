/* Shared helpers for the WeKnora wiki mockups: inline icons, KB header, MOCK STATE bar. No network. */
(function () {
  var P = {
    search: '<circle cx="11" cy="11" r="7"/><path d="M20 20l-4-4"/>',
    folder: '<path d="M3 6a2 2 0 012-2h4l2 2h8a2 2 0 012 2v9a2 2 0 01-2 2H5a2 2 0 01-2-2z"/>',
    'folder-add': '<path d="M3 6a2 2 0 012-2h4l2 2h8a2 2 0 012 2v9a2 2 0 01-2 2H5a2 2 0 01-2-2z"/><path d="M12 10v6M9 13h6"/>',
    file: '<path d="M6 3h8l5 5v13H6z"/><path d="M14 3v5h5"/>',
    'file-add': '<path d="M6 3h8l5 5v13H6z"/><path d="M12 11v6M9 14h6"/>',
    'file-code': '<path d="M6 3h8l5 5v13H6z"/><path d="M10 13l-2 2 2 2M14 13l2 2-2 2"/>',
    'file-unknown': '<path d="M6 3h8l5 5v13H6z"/><path d="M10 13a2 2 0 114 0c0 1.5-2 1.5-2 3M12 18.5v.1"/>',
    'chevron-right': '<path d="M9 5l7 7-7 7"/>', 'chevron-down': '<path d="M5 9l7 7 7-7"/>', 'chevron-up': '<path d="M5 15l7-7 7 7"/>',
    'tree-list': '<path d="M4 5h6M4 12h6M4 19h6M14 5h6M14 12h6M14 19h6M10 5v14"/>',
    'view-list': '<path d="M4 6h16M4 12h16M4 18h16"/>',
    edit: '<path d="M4 20h4L19 9l-4-4L4 16z"/><path d="M13 7l4 4"/>',
    history: '<path d="M4 12a8 8 0 108-8 8 8 0 00-6 2.7L4 9"/><path d="M4 4v5h5M12 8v4l3 2"/>',
    'chart-bubble': '<circle cx="7" cy="8" r="3.5"/><circle cx="16.5" cy="7" r="2.5"/><circle cx="14" cy="16.5" r="4"/>',
    delete: '<path d="M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13M10 11v6M14 11v6"/>',
    time: '<circle cx="12" cy="12" r="9"/><path d="M12 7v5l3 2"/>',
    'arrow-left': '<path d="M19 12H5M11 6l-6 6 6 6"/>',
    'arrow-right-circle': '<circle cx="12" cy="12" r="9"/><path d="M8 12h8M13 8l4 4-4 4"/>',
    link: '<path d="M10 14a4 4 0 005.7 0l3-3a4 4 0 00-5.7-5.7l-1 1M14 10a4 4 0 00-5.7 0l-3 3a4 4 0 005.7 5.7l1-1"/>',
    'error-circle': '<circle cx="12" cy="12" r="9"/><path d="M12 7v6M12 16.5v.1"/>',
    'error-circle-filled': '<circle cx="12" cy="12" r="9" fill="currentColor"/><path d="M12 7v6M12 16.5v.1" stroke="#fff"/>',
    'info-circle': '<circle cx="12" cy="12" r="9"/><path d="M12 11v6M12 7.5v.1"/>',
    more: '<circle cx="5" cy="12" r="1"/><circle cx="12" cy="12" r="1"/><circle cx="19" cy="12" r="1"/>',
    check: '<path d="M5 12.5l4.5 4.5L19 7"/>', close: '<path d="M6 6l12 12M18 6L6 18"/>',
    tag: '<path d="M3 12V4h8l10 10-8 8z"/><circle cx="7.5" cy="8.5" r="1"/>',
    lightbulb: '<path d="M9 18h6M10 21h4M12 3a6 6 0 00-3.5 10.9c.6.5 1 1.2 1 2.1h5c0-.9.4-1.6 1-2.1A6 6 0 0012 3z"/>',
    relativity: '<circle cx="12" cy="12" r="2"/><ellipse cx="12" cy="12" rx="9" ry="4"/><ellipse cx="12" cy="12" rx="9" ry="4" transform="rotate(60 12 12)"/><ellipse cx="12" cy="12" rx="9" ry="4" transform="rotate(120 12 12)"/>',
    'view-module': '<rect x="4" y="4" width="7" height="7"/><rect x="13" y="4" width="7" height="7"/><rect x="4" y="13" width="7" height="7"/><rect x="13" y="13" width="7" height="7"/>',
    catalog: '<path d="M5 4h14v16H5zM9 4v16M12 8h4M12 12h4"/>',
    browse: '<path d="M2 12s4-7 10-7 10 7 10 7-4 7-10 7S2 12 2 12z"/><circle cx="12" cy="12" r="3"/>',
    'browse-off': '<path d="M2 12s4-7 10-7c2 0 3.800.7 5.200 1.700M22 12s-4 7-10 7c-2 0-3.800-.7-5.200-1.700M4 4l16 16"/>',
    rollback: '<path d="M9 7L4 12l5 5"/><path d="M4 12h10a6 6 0 010 12" transform="translate(0 -4)"/>',
    user: '<circle cx="12" cy="8" r="4"/><path d="M4 21a8 8 0 0116 0"/>',
    tools: '<path d="M14 6a4 4 0 005 5l-9 9a2.100 2.100 0 01-3-3l9-9a4 4 0 01-2-2z"/>',
    'help-circle': '<circle cx="12" cy="12" r="9"/><path d="M9.500 9.500a2.500 2.500 0 115 0c0 1.500-2.500 2-2.500 4M12 17v.1"/>',
    focus: '<circle cx="12" cy="12" r="3"/><path d="M4 9V4h5M20 9V4h-5M4 15v5h5M20 15v5h-5"/>',
    setting: '<circle cx="12" cy="12" r="3"/><path d="M12 2v3M12 19v3M2 12h3M19 12h3M5 5l2 2M17 17l2 2M19 5l-2 2M7 17l-2 2"/>',
    'book-open': '<path d="M12 6c-2-1.500-5-2-9-2v14c4 0 7 .5 9 2 2-1.500 5-2 9-2V4c-4 0-7 .5-9 2zM12 6v14"/>',
    relation: '<circle cx="5" cy="12" r="2.500"/><circle cx="19" cy="6" r="2.500"/><circle cx="19" cy="18" r="2.500"/><path d="M7.500 11l9-4M7.500 13l9 4"/>',
    image: '<rect x="3" y="4" width="18" height="16" rx="2"/><circle cx="9" cy="10" r="2"/><path d="M4 19l5-5 4 4 3-3 4 4"/>',
    refresh: '<path d="M20 11a8 8 0 00-14-4L4 9M4 4v5h5M4 13a8 8 0 0014 4l2-2M20 20v-5h-5"/>',
    'lock-on': '<rect x="5" y="11" width="14" height="9" rx="1"/><path d="M8 11V8a4 4 0 118 0v3"/>',
    'file-copy': '<rect x="8" y="8" width="12" height="13" rx="1"/><path d="M16 8V4H4v13h4"/>',
    wiki: '<path d="M12 6c-2-1.500-5-2-9-2v14c4 0 7 .5 9 2 2-1.500 5-2 9-2V4c-4 0-7 .5-9 2z"/>'
  };
  window.W = {
    ic: function (n, s) {
      return '<svg class="i" viewBox="0 0 24 24"' + (s ? ' style="font-size:' + s + 'px"' : '') + '>' + (P[n] || '') + '</svg>';
    },
    /* KB detail header: breadcrumb + view tabs (KnowledgeBase.vue). active: documents|wiki|graph|gallery */
    header: function (active, indexing) {
      var ic = W.ic, tabs = [['documents', 'file', 'Documents'], ['wiki', 'book-open', 'Wiki'], ['graph', 'relation', 'Graph'], ['gallery', 'image', 'Gallery']];
      var t = tabs.map(function (x) {
        var ind = indexing && (x[0] === 'wiki' || x[0] === 'graph');
        var href = { wiki: 'WikiBrowser.html', graph: 'WikiGraph.html' }[x[0]];
        return '<button class="kb-view-tab' + (x[0] === active ? ' active' : '') + '"' + (href ? ' onclick="location.href=\'' + href + '\'"' : '') + '>' +
          (ind ? '<span class="t-loading"></span>' : ic(x[1], 16)) + '<span>' + x[2] + '</span></button>';
      }).join('');
      return '<div class="kb-head"><h2 class="kb-title"><button class="crumb">Knowledge Bases</button>' + ic('chevron-right') +
        '<button class="crumb cur">Engineering Handbook ' + ic('chevron-down') + '</button>' + ic('chevron-right') +
        '<div class="kb-view-tabs">' + t + '</div><div class="kb-title-actions"><span class="round-btn">' + ic('info-circle') + '</span><span class="round-btn">' + ic('setting') + '</span></div></h2>' +
        '<p class="kb-sub">How the platform team builds, ships and operates services.</p></div>';
    },
    /* MOCK STATE bar. states: [[key,label],...]; render(key) fills the stage. State kept in location.hash. */
    states: function (list, render, extra) {
      var bar = document.createElement('div'); bar.className = 'mock-bar';
      document.body.insertBefore(bar, document.body.firstChild);
      function go(k) {
        history.replaceState(null, '', '#' + k);
        bar.querySelectorAll('button').forEach(function (b) { b.classList.toggle('on', b.dataset.k === k); });
        render(k);
      }
      bar.innerHTML = '<a class="home" href="index.html">&larr; catalog</a><b>MOCK STATE</b>' +
        list.map(function (s) { return s === '|' ? '<span class="sep"></span>' : '<button data-k="' + s[0] + '">' + s[1] + '</button>'; }).join('');
      bar.addEventListener('click', function (e) { var k = e.target.dataset && e.target.dataset.k; if (k) go(k); });
      var first = list.filter(function (s) { return s !== '|'; });
      var h = location.hash.slice(1);
      go(first.some(function (s) { return s[0] === h; }) ? h : first[0][0]);
      return go;
    },
    toast: function (kind, msg) {
      return '<div class="toast ' + kind + '">' + W.ic(kind === 'success' ? 'check' : 'error-circle', 16) + msg + '</div>';
    }
  };
})();
