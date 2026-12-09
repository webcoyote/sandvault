// Site behavior: theme toggle, mobile menu, copy buttons, tabs.
(function () {
  'use strict';

  // ---- Theme -----------------------------------------------------------
  document.querySelectorAll('.theme-toggle').forEach(function (btn) {
    btn.addEventListener('click', function () {
      var dark = document.documentElement.classList.toggle('dark');
      localStorage.setItem('colorTheme', dark ? 'dark' : 'light');
    });
  });

  // ---- Mobile menu -----------------------------------------------------
  var menuBtn = document.querySelector('.menu-toggle');
  var menu = document.getElementById('mobile-menu');
  if (menuBtn && menu) {
    menuBtn.addEventListener('click', function () {
      var open = menu.classList.toggle('mobile-menu--open');
      menuBtn.setAttribute('aria-expanded', open ? 'true' : 'false');
    });
  }

  // ---- Docs sidebar (small screens) -------------------------------------
  var sideBtn = document.querySelector('.docs-nav-toggle');
  var side = document.querySelector('.docs-sidebar');
  if (sideBtn && side) {
    sideBtn.addEventListener('click', function () {
      var open = side.classList.toggle('docs-sidebar--open');
      sideBtn.setAttribute('aria-expanded', open ? 'true' : 'false');
    });
  }

  // ---- Copy to clipboard -----------------------------------------------
  function flash(btn) {
    btn.classList.add('copied');
    setTimeout(function () { btn.classList.remove('copied'); }, 1400);
  }
  function copy(text, btn) {
    if (!navigator.clipboard) return;
    navigator.clipboard.writeText(text).then(function () { flash(btn); });
  }
  document.addEventListener('click', function (e) {
    var btn = e.target.closest('.copy-btn');
    if (!btn) return;
    var text = btn.getAttribute('data-copy');
    if (text === null) {
      var pre = btn.parentElement.querySelector('pre');
      text = pre ? pre.innerText : '';
    }
    copy(text.replace(/\n$/, ''), btn);
  });

  // Add copy buttons to code blocks in prose.
  var copyIcon = '<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><rect width="14" height="14" x="8" y="8" rx="2"/><path d="M4 16c-1.1 0-2-.9-2-2V4c0-1.1.9-2 2-2h10c1.1 0 2 .9 2 2"/></svg>';
  document.querySelectorAll('.prose pre').forEach(function (pre) {
    var wrap = document.createElement('div');
    wrap.className = 'code-wrap';
    pre.parentNode.insertBefore(wrap, pre);
    wrap.appendChild(pre);
    var btn = document.createElement('button');
    btn.type = 'button';
    btn.className = 'copy-btn';
    btn.setAttribute('aria-label', 'Copy code');
    btn.innerHTML = copyIcon;
    wrap.appendChild(btn);
  });

  // Style "**Warning:**" callouts.
  document.querySelectorAll('.prose blockquote').forEach(function (bq) {
    var first = bq.querySelector('p > strong:first-child');
    if (first && /^(warning|caution)\b/i.test(first.textContent)) bq.classList.add('warning');
  });

  // ---- Tabs --------------------------------------------------------------
  // Markup: [data-tabs] > [role=tablist] > button[role=tab][aria-controls]
  //         and [role=tabpanel][id] siblings.
  document.querySelectorAll('[data-tabs]').forEach(function (root) {
    var tabs = Array.prototype.slice.call(root.querySelectorAll('[role="tab"]'));
    function select(tab, focus) {
      tabs.forEach(function (t) {
        var on = t === tab;
        t.setAttribute('aria-selected', on ? 'true' : 'false');
        t.tabIndex = on ? 0 : -1;
        var panel = document.getElementById(t.getAttribute('aria-controls'));
        if (panel) panel.hidden = !on;
      });
      if (focus) tab.focus();
    }
    tabs.forEach(function (tab, i) {
      tab.addEventListener('click', function () { select(tab, false); });
      tab.addEventListener('keydown', function (e) {
        var n = null;
        if (e.key === 'ArrowRight') n = tabs[(i + 1) % tabs.length];
        if (e.key === 'ArrowLeft') n = tabs[(i - 1 + tabs.length) % tabs.length];
        if (n) { e.preventDefault(); select(n, true); }
      });
    });
  });
})();
