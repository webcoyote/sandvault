(function() {
  var searchToggles = document.querySelectorAll('.search-toggle');
  var searchOverlay = document.getElementById('search-overlay');
  var searchInput = document.getElementById('search-input');
  var searchResults = document.getElementById('search-results');
  var searchClose = document.querySelector('.search-close');
  if (!searchToggles.length || !searchOverlay || !searchInput || !searchResults) return;

  var index = null;
  var loadPromise = null;
  var scriptEl = document.currentScript || document.querySelector('script[data-elasticlunr-url]');

  function loadScript(src) {
    return new Promise(function(resolve, reject) {
      var s = document.createElement('script');
      s.src = src;
      s.onload = resolve;
      s.onerror = reject;
      document.head.appendChild(s);
    });
  }

  function loadIndex() {
    if (loadPromise) return loadPromise;
    var elasticUrl = scriptEl && scriptEl.getAttribute('data-elasticlunr-url');
    var indexUrl = scriptEl && scriptEl.getAttribute('data-search-index-url');
    loadPromise = Promise.all([
      loadScript(elasticUrl),
      fetch(indexUrl)
        .then(function(res) {
          if (!res.ok) throw new Error('HTTP ' + res.status);
          var stream = res.body.pipeThrough(new DecompressionStream('gzip'));
          return new Response(stream).json();
        })
    ])
      .then(function(results) {
        index = elasticlunr.Index.load(results[1]);
      })
      .catch(function(e) {
        loadPromise = null;
        console.error('Failed to load search index', e);
      });
    return loadPromise;
  }

  function openSearch() {
    searchOverlay.classList.add('search-overlay--open');
    searchOverlay.setAttribute('aria-hidden', 'false');
    loadIndex().then(function() {
      var q = searchInput.value.trim();
      if (q) doSearch(q);
    });
    setTimeout(function() { searchInput.focus(); }, 50);
  }

  function closeSearch() {
    searchOverlay.classList.remove('search-overlay--open');
    searchOverlay.setAttribute('aria-hidden', 'true');
    searchInput.value = '';
    searchResults.innerHTML = '';
  }

  function escapeHtml(s) {
    return String(s).replace(/[&<>"']/g, function(c) {
      return { '&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;' }[c];
    });
  }

  function renderResults(results) {
    if (!results.length) {
      searchResults.innerHTML = '<li class="search-empty">No results</li>';
      return;
    }
    var html = '';
    for (var i = 0; i < Math.min(results.length, 20); i++) {
      var r = results[i];
      var doc = r.doc || (index.documentStore && index.documentStore.getDoc(r.ref));
      if (!doc) continue;
      var title = escapeHtml(doc.title || r.ref);
      var body = escapeHtml((doc.body || doc.description || '').slice(0, 180));
      var href = r.ref;
      try { href = new URL(r.ref, window.location.href).pathname; } catch (e) {}
      html += '<li class="search-result"><a href="' + escapeHtml(href) + '">' +
              '<div class="search-result__title">' + title + '</div>' +
              '<div class="search-result__body">' + body + '</div>' +
              '</a></li>';
    }
    searchResults.innerHTML = html;
  }

  function doSearch(q) {
    if (!index || !q || q.length < 2) {
      searchResults.innerHTML = '';
      return;
    }
    var results = index.search(q, {
      bool: 'AND',
      expand: true,
      fields: {
        title: { boost: 5 },
        description: { boost: 2 },
        body: { boost: 1 }
      }
    });
    // Attach docs for rendering
    results.forEach(function(r) {
      r.doc = index.documentStore.getDoc(r.ref);
    });
    // Sort by section order, then by relevance within each section
    // sv2 docs first (the site leads with sv2), then sv docs, then the rest.
    var sectionOrder = ['/docs/sv2/', '/docs/sv/'];
    function sectionRank(ref) {
      var path = ref;
      try { path = new URL(ref, window.location.href).pathname; } catch (e) {}
      for (var i = 0; i < sectionOrder.length; i++) {
        if (path.indexOf(sectionOrder[i]) === 0) return i;
      }
      return sectionOrder.length;
    }
    results.sort(function(a, b) {
      var ra = sectionRank(a.ref), rb = sectionRank(b.ref);
      if (ra !== rb) return ra - rb;
      return b.score - a.score;
    });
    renderResults(results);
  }

  searchToggles.forEach(function(btn) {
    btn.addEventListener('click', function(e) {
      e.stopPropagation();
      openSearch();
    });
  });
  if (searchClose) {
    searchClose.addEventListener('click', closeSearch);
  }
  searchOverlay.addEventListener('click', function(e) {
    if (e.target === searchOverlay) closeSearch();
  });
  document.addEventListener('keydown', function(e) {
    if (e.key === 'Escape' && searchOverlay.classList.contains('search-overlay--open')) {
      closeSearch();
    }
    if ((e.key === '/' || (e.key === 'k' && (e.metaKey || e.ctrlKey))) &&
        !searchOverlay.classList.contains('search-overlay--open')) {
      var tag = document.activeElement && document.activeElement.tagName;
      if (tag === 'INPUT' || tag === 'TEXTAREA') return;
      e.preventDefault();
      openSearch();
    }
  });

  var debounceTimer;
  searchInput.addEventListener('input', function() {
    clearTimeout(debounceTimer);
    var q = searchInput.value.trim();
    debounceTimer = setTimeout(function() { doSearch(q); }, 120);
  });
})();
