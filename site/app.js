/* Prototype Rust progress dashboard — renders site/data.json (no dependencies). */
(function () {
  'use strict';

  var STATUS = {
    verified: { label: 'Verified', long: 'Exit gate green — checked against real game files, unit tests or the device' },
    needs_device_test: { label: 'Device check', long: 'Implemented — waiting for a manual on-device tap pass' },
    in_progress: { label: 'In progress', long: 'Active right now' },
    todo: { label: 'Queued', long: 'On the roadmap, not started' }
  };
  var data = null;
  var lastFocus = null;

  function $(id) { return document.getElementById(id); }
  function esc(s) {
    return String(s == null ? '' : s)
      .replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;')
      .replace(/"/g, '&quot;').replace(/'/g, '&#39;');
  }
  function fmt(n) { return Number(n || 0).toLocaleString('en-US'); }
  function pctStr(n) { return (Math.round(Number(n || 0) * 10) / 10).toFixed(1) + '%'; }
  function statusPill(status, big) {
    var st = STATUS[status] || STATUS.todo;
    return '<span class="pill ' + esc(status) + (big ? ' big' : '') + '">' + esc(st.label) + '</span>';
  }
  function repoBlob(path) { return data.repo_url + '/blob/main/' + path; }
  function taskLine(t, extra) {
    if (!t) return '';
    var meta = '';
    if (t.priority != null) meta += 'prio ' + esc(t.priority);
    if (t.phase_name) meta += (meta ? ' · ' : '') + 'phase ' + esc(t.phase);
    if (extra) meta += (meta ? ' · ' : '') + esc(extra);
    return '<button type="button" class="task-line task-link" data-open-task="' + esc(t.id) + '">' +
      '<span class="task-id">' + esc(t.id) + '</span>' +
      statusPill(t.status) +
      '<span class="task-title">' + esc(t.title) + '</span>' +
      (meta ? '<span class="task-meta">' + meta + '</span>' : '') +
      '</button>';
  }

  // ---------------------------------------------------------------- overview
  function renderSummary() {
    var h = data.headline;
    $('big-pct').textContent = pctStr(h.verified_pct);
    $('hero-chip').innerHTML = '<b>' + fmt(h.verified) + ' / ' + fmt(h.total) + '</b> milestones verified';
    var p1 = h.phase1 || {};
    $('hero-copy').textContent =
      'Phase 1 front-end is ' + fmt(p1.verified) + ' / ' + fmt(p1.total) + ' verified' +
      (p1.needs_device_test ? ' with ' + p1.needs_device_test + ' device checks pending' : '') +
      '. Verified means the exit gate ran green against the real game files, unit tests or the test device.';

    var segs = [
      ['verified', h.verified, h.verified_pct],
      ['needs_device_test', h.needs_device_test, h.needs_device_test_pct],
      ['in_progress', h.in_progress, h.in_progress_pct],
      ['todo', h.todo, h.todo_pct]
    ];
    var bar = '';
    segs.forEach(function (s) {
      if (s[1] > 0) {
        bar += '<span class="s-' + s[0] + '" style="width:' + (100 * s[1] / h.total).toFixed(3) +
          '%" title="' + esc(STATUS[s[0]].label) + ': ' + s[1] + '"></span>';
      }
    });
    $('stack-bar').innerHTML = bar;
    $('stack-bar').setAttribute('aria-label',
      'Verified ' + h.verified + ' of ' + h.total + ', device check ' + h.needs_device_test +
      ', in progress ' + h.in_progress + ', queued ' + h.todo);

    var legend = '';
    segs.forEach(function (s) {
      legend += '<li><span class="dot ' + s[0] + '"></span><div><b>' + fmt(s[1]) + ' · ' + pctStr(s[2]) +
        '</b><small>' + esc(STATUS[s[0]].label) + ' — ' + esc(STATUS[s[0]].long) + '</small></div></li>';
    });
    $('legend').innerHTML = legend;

    var m = data.metrics;
    var facts = [
      [fmt(data.gates_passed), 'gate tests green' + (data.gates_ignored ? ' · ' + data.gates_ignored + ' ignored' : '')],
      [fmt(m.evidence_tags), 'evidence tags · ' + m.specs + ' specs'],
      [fmt(m.rust_lines), 'lines of Rust · ' + m.crates + ' crates'],
      [fmt(m.tests_in_source), '#[test] functions in source']
    ];
    $('facts').innerHTML = facts.map(function (f) {
      return '<div><b>' + esc(f[0]) + '</b><small>' + esc(f[1]) + '</small></div>';
    }).join('');

    $('summary-foot').innerHTML =
      'Generated <span class="mono">' + esc(data.generated_at_ist) + '</span> from ' +
      '<a href="' + repoBlob('ROADMAP.json') + '" target="_blank" rel="noopener">ROADMAP.json</a>, ' +
      '<a href="' + repoBlob('SPECS') + '" target="_blank" rel="noopener">SPECS/</a> and ' +
      '<a href="' + repoBlob('site/data.json') + '" target="_blank" rel="noopener">git history</a>. ' +
      'HEAD <span class="mono">' + esc(data.head) + '</span> · Block ' + esc(data.block) + '.';
  }

  // ---------------------------------------------------------------- tile map
  function renderMap() {
    $('tile-legend').innerHTML = ['verified', 'needs_device_test', 'in_progress', 'todo'].map(function (s) {
      return '<span><i class="' + s + '"></i>' + esc(STATUS[s].label) + '</span>';
    }).join('');

    var html = '';
    data.phases.forEach(function (p) {
      var tiles = p.tasks.map(function (t) {
        var d = data.task_details[t.id] || {};
        var r = t.rect;
        var style = 'left:' + (r.x * 100).toFixed(3) + '%;top:' + (r.y * 100).toFixed(3) +
          '%;width:' + (r.w * 100).toFixed(3) + '%;height:' + (r.h * 100).toFixed(3) + '%;';
        var label = t.id + ': ' + t.title + ' — ' + (STATUS[t.status] || STATUS.todo).label;
        var title = t.id + ' — ' + t.title + ' (' + (STATUS[t.status] || STATUS.todo).label + ')';
        return '<button type="button" class="tile status-' + esc(t.status) + ' tone-' + esc(t.tone || 0) +
          '" style="' + style + '" data-task="' + esc(t.id) + '" title="' + esc(title) +
          '" aria-label="' + esc(label) + '"><span class="tid">' + esc(t.id) + '</span></button>';
      }).join('');
      html += '<article class="phase-card span-' + esc(p.span) + ' status-' + esc(p.status) +
        '" aria-label="Phase ' + p.id + ': ' + esc(p.name) + '">' +
        '<div class="phase-head" title="' + esc(p.blurb || p.name) + '">' +
          '<div class="ph-left"><span class="ph-dot"></span><span class="ph-num">P' + p.id + '</span>' +
          '<span class="ph-name">' + esc(p.short) + '</span></div>' +
          '<div class="ph-stats"><span class="ph-pct">' + Math.round(p.pct) + '%</span>' +
          '<span class="ph-count">' + p.verified + '/' + p.total + '</span></div>' +
        '</div>' +
        '<div class="phase-body">' + tiles + '</div>' +
      '</article>';
    });
    $('map-grid').innerHTML = html;
    requestAnimationFrame(updateTileLabels);
  }

  function updateTileLabels() {
    var tiles = document.querySelectorAll('.tile');
    for (var i = 0; i < tiles.length; i++) {
      var el = tiles[i];
      var show = el.clientWidth >= 40 && el.clientHeight >= 22;
      if (show !== el.classList.contains('show-label')) el.classList.toggle('show-label', show);
    }
  }
  var resizeTimer = null;
  window.addEventListener('resize', function () {
    clearTimeout(resizeTimer);
    resizeTimer = setTimeout(updateTileLabels, 80);
  });

  // ---------------------------------------------------------------- pipeline
  function renderPipeline() {
    var html = data.pipeline.map(function (p) {
      var title = 'Phase ' + p.id + ': ' + p.verified + ' / ' + p.total + ' verified';
      return '<li class="stage ' + esc(p.status) + '" title="' + esc(title) + '">' +
        '<span class="num">' + p.id + '</span><span>' + esc(p.label) + '</span>' +
        '<span class="pct">' + Math.round(p.pct) + '%</span></li>';
    }).join('');
    $('pipeline-list').innerHTML = html;

    var parts = [];
    var seen = {};
    if (data.active && data.active.phase === 1) {
      parts.push({ t: data.active, label: 'IN FLIGHT' });
      seen[data.active.id] = true;
    }
    data.next.forEach(function (t) {
      if (parts.length < 3 && !seen[t.id]) { parts.push({ t: t, label: 'NEXT' }); seen[t.id] = true; }
    });
    if (parts.length) {
      var nxt = parts.map(function (p) {
        return '<a href="#" data-open-task="' + esc(p.t.id) + '" style="color:inherit"><strong>' +
          esc(p.t.id) + '</strong> ' + esc(p.t.title) + '</a>';
      }).join('<span style="color:var(--dim)"> → </span>');
      $('next-banner').innerHTML = '<b>NEXT</b><span>' + nxt + '</span>';
    } else {
      $('next-banner').textContent = 'Phase 1 queue empty — see the task map for later phases.';
    }
  }

  // ---------------------------------------------------------------- focus
  function renderFocus() {
    var active = data.active;
    if (active) {
      $('active-task').innerHTML =
        '<div style="display:flex;gap:7px;align-items:center;flex-wrap:wrap"><span class="task-id">' +
        esc(active.id) + '</span>' + statusPill(active.status, true) + '</div>' +
        '<div class="task-title" style="font-size:17px;margin:7px 0 5px">' + esc(active.title) + '</div>' +
        '<div class="task-meta">' + esc(active.phase_name || '') + '</div>' +
        '<p class="d-notes" style="margin-top:8px;font-size:12.5px">' +
        esc(clip(active.notes, 300)) + '</p>' +
        '<div style="margin-top:9px"><button type="button" class="task-link mini-btn" data-open-task="' +
        esc(active.id) + '">Open notes &amp; evidence →</button></div>';
    } else {
      $('active-task').innerHTML = '<div class="empty-note">No task is marked in progress. The next queued item is below.</div>' +
        taskLine(data.next[0]);
    }

    var nextHtml = data.next.map(function (t) { return taskLine(t); }).join('');
    $('next-tasks').innerHTML = nextHtml || '<div class="empty-note">Phase 1 queue is empty.</div>';

    var devHtml = data.device_pending.map(function (t) {
      return taskLine(t, t.id === 'P1-34' ? 'p136 passed' : (t.id === 'P1-12b' ? 'p136 passed' : null));
    }).join('');
    $('device-tasks').innerHTML = devHtml || '<div class="empty-note">Nothing waiting for device checks.</div>';
  }
  function clip(s, n) {
    s = String(s || '');
    return s.length > n ? s.slice(0, n - 1).trimEnd() + '…' : s;
  }

  // ---------------------------------------------------------------- gates
  function renderGates() {
    var total = data.gates_passed || 1;
    $('gate-grid').innerHTML = data.gates.map(function (g) {
      var share = 100 * Number(g.passed || 0) / total;
      var ignored = g.ignored ? ' · ' + g.ignored + ' ignored' : '';
      return '<div class="gate"><div class="g-name" title="' + esc(g.name) + '">' + esc(g.name) + '</div>' +
        '<div class="g-num">' + fmt(g.passed) + '<small>passed' + esc(ignored) + '</small></div>' +
        '<div class="g-bar" title="' + share.toFixed(1) + '% of gate tests"><span style="width:' +
        share.toFixed(1) + '%"></span></div>' +
        '<div class="g-flag" title="' + esc(g.flag) + '">' + esc(g.flag) + '</div></div>';
    }).join('');
    var extras = fmt(data.metrics.tests_in_source) + ' #[test] functions in source · ' +
      fmt(data.metrics.evidence_tags) + ' evidence tags across ' + data.metrics.specs + ' specs · ' +
      'bar width = share of gate tests.';
    $('gates-note').textContent = (data.gates_note ? data.gates_note + ' ' : '') + extras;
  }

  // ---------------------------------------------------------------- crates
  function renderCrates() {
    var m = data.metrics;
    $('crate-note').textContent = m.crates + ' crates · ' + fmt(m.rust_files) + ' source files · ' + fmt(m.rust_lines) + ' lines';
    var rows = '<div class="row row-head crate-row"><span>CRATE</span><span>AUDIT</span><span style="text-align:right">LOC</span><span style="text-align:right">TESTS</span></div>';
    data.crates.forEach(function (c) {
      var st = String(c.status || 'partial').toLowerCase();
      var dotClass = st === 'working' ? '' : (st === 'partial' ? 'partial' : (st === 'stub' ? 'stub' : 'unclassified'));
      var note = st === 'working' ? '' : c.note;
      var rowTitle = c.name + ' — ' + c.status + (note ? ': ' + note : '');
      rows += '<div class="row crate-row" title="' + esc(rowTitle) + '">' +
        '<div class="crate-name"><span class="cdot ' + dotClass + '"></span><span class="cshort">' + esc(c.name) + '</span></div>' +
        '<span class="pill ' + (st === 'working' ? 'verified' : 'needs_device_test') + '">' + esc(c.status) + '</span>' +
        '<span class="crate-stat">' + fmt(c.loc) + '</span>' +
        '<span class="crate-stat">' + fmt(c.tests) + '</span>' +
        (note ? '<div class="crate-note">' + esc(clip(note, 160)) + '</div>' : '') +
      '</div>';
    });
    $('crate-list').innerHTML = rows;
  }

  // ---------------------------------------------------------------- specs
  function renderSpecs() {
    var m = data.metrics;
    $('evidence-note').textContent = m.specs + ' specs · ' + m.evidence_tags + ' [EVIDENCE] tags';
    var rows = data.specs.map(function (s) {
      return '<a class="row spec-row" href="' + esc(s.url) + '" target="_blank" rel="noopener" title="' + esc(s.title) + '">' +
        '<div><div class="spec-title">' + esc(s.title) + '</div><div class="spec-file">SPECS/' + esc(s.file) + '</div></div>' +
        '<span class="spec-ev">' + fmt(s.evidence) + ' evidence</span>' +
        '<span class="spec-lines">' + fmt(s.lines) + ' ln&nbsp;↗</span></a>';
    }).join('');
    $('spec-list').innerHTML = rows;
  }

  // ---------------------------------------------------------------- devlog
  function renderDevlog() {
    $('devlog-entries').innerHTML = data.commits.slice(0, 24).map(function (c, i) {
      var bullets = c.bullets.length
        ? '<ul>' + c.bullets.map(function (b) { return '<li>' + esc(b) + '</li>'; }).join('') + '</ul>'
        : '';
      var when = String(c.date || '').slice(0, 16);
      return '<details class="entry"' + (i < 2 ? ' open' : '') + '>' +
        '<summary><time datetime="' + esc(when) + '">' + esc(when) + '</time><h3>' + esc(c.subject) + '</h3></summary>' +
        '<div class="entry-body">' + bullets +
        '<div class="entry-meta">commit <a href="' + esc(c.url) + '" target="_blank" rel="noopener">' + esc(c.sha) + ' ↗</a></div>' +
        '</div></details>';
    }).join('');
  }

  // ---------------------------------------------------------------- gallery
  function renderGallery() {
    $('gallery-grid').innerHTML = data.gallery.map(function (g, i) {
      return '<figure class="shot" tabindex="0" role="button" data-shot="' + i + '" aria-label="Open image: ' + esc(g.title) + '">' +
        '<div class="img-wrap"><img loading="lazy" src="' + esc(g.file) + '" alt="' + esc(g.title) + '">' +
        '<span class="tag">' + esc(g.tag || '') + '</span></div>' +
        '<figcaption><b>' + esc(g.title) + '</b><span>' + esc(g.note) + '</span></figcaption></figure>';
    }).join('');
  }

  // ---------------------------------------------------------------- misc
  function renderMisc() {
    $('head-line').textContent = 'Block ' + data.block + ' · ' + data.head;
    $('gh-link').href = data.repo_url;
    $('honesty-links').innerHTML = [
      ['ROADMAP.json', repoBlob('ROADMAP.json')],
      ['STATE.md', repoBlob('STATE.md')],
      ['SPECS/', repoBlob('SPECS')],
      ['data.json', repoBlob('site/data.json')],
      ['gen_site.py', repoBlob('scripts/gen_site.py')],
      ['Pages workflow', repoBlob('.github/workflows/pages.yml')],
      ['GitHub repo ↗', data.repo_url]
    ].map(function (l) {
      return '<a href="' + l[1] + '" target="_blank" rel="noopener">' + esc(l[0]) + '</a>';
    }).join('');
    $('footer-meta').innerHTML =
      'Generated ' + esc(data.generated_at_ist) + '<br>' + esc(data.generated_at) + '<br>' +
      'HEAD <a href="' + data.repo_url + '/commit/' + esc(data.head) + '" target="_blank" rel="noopener">' +
      esc(data.head) + '</a> · Block ' + esc(data.block) + '<br>' +
      esc(data.device || '') + (data.apk ? '<br>' + esc(data.apk) : '');
  }

  // ---------------------------------------------------------------- drawer
  function openTask(id) {
    var d = data.task_details[id];
    if (!d) return;
    lastFocus = document.activeElement;
    var refs = (d.evidence_refs || []).map(function (r) { return '<li>' + esc(r) + '</li>'; }).join('');
    var html = '<div class="d-eyebrow">' + esc(d.phase_name || '') + '</div>' +
      '<div class="d-id">' + esc(d.id) + '</div>' +
      '<h3 class="d-title">' + esc(d.title) + '</h3>' +
      '<div class="d-meta">' + statusPill(d.status, true) +
      '<span class="pill todo big">Phase ' + esc(d.phase) + '</span>' +
      (d.priority != null ? '<span class="pill todo big">Priority ' + esc(d.priority) + '</span>' : '') +
      (d.verified_at ? '<span class="pill verified big">Verified ' + esc(d.verified_at) + '</span>' : '') +
      '</div>' +
      '<div class="d-section"><h4>What this covers</h4><p class="d-notes">' + esc(d.notes || '—') + '</p></div>' +
      (d.status_note ? '<div class="d-section"><h4>Status note</h4><p class="d-notes">' + esc(d.status_note) + '</p></div>' : '') +
      '<div class="d-section"><h4>Evidence references (' + (d.evidence_refs || []).length + ')</h4>' +
      (refs ? '<ul class="d-list">' + refs + '</ul>' : '<p class="empty-note">None recorded yet.</p>') + '</div>' +
      '<div class="d-section"><h4>Exit gate command</h4><pre class="d-code">' + esc(d.exit_gate_cmd || '—') + '</pre></div>' +
      '<div class="d-links"><a class="btn" href="' + repoBlob('ROADMAP.json') + '" target="_blank" rel="noopener">ROADMAP.json ↗</a>' +
      '<a class="btn" href="' + repoBlob('STATE.md') + '" target="_blank" rel="noopener">STATE.md ↗</a></div>';
    $('drawer-body').innerHTML = html;
    $('drawer').classList.add('open');
    $('drawer').setAttribute('aria-hidden', 'false');
    $('scrim').classList.add('open');
    document.body.classList.add('lock');
    $('drawer-close').focus();
  }
  function closeTask() {
    $('drawer').classList.remove('open');
    $('drawer').setAttribute('aria-hidden', 'true');
    $('scrim').classList.remove('open');
    if (!$('lightbox').hidden) return;
    document.body.classList.remove('lock');
    if (lastFocus && lastFocus.focus) lastFocus.focus();
  }

  function openLightbox(i) {
    var g = data.gallery[i];
    if (!g) return;
    lastFocus = document.activeElement;
    $('lightbox-img').src = g.file;
    $('lightbox-img').alt = g.title;
    $('lightbox-cap').textContent = g.title + ' — ' + g.note;
    $('lightbox').hidden = false;
    document.body.classList.add('lock');
    $('lightbox-close').focus();
  }
  function closeLightbox() {
    $('lightbox').hidden = true;
    if (!$('drawer').classList.contains('open')) document.body.classList.remove('lock');
    if (lastFocus && lastFocus.focus) lastFocus.focus();
  }

  function bind() {
    $('map-grid').addEventListener('click', function (e) {
      var tile = e.target.closest ? e.target.closest('.tile') : null;
      if (tile) openTask(tile.getAttribute('data-task'));
    });
    document.addEventListener('click', function (e) {
      var open = e.target.closest ? e.target.closest('[data-open-task]') : null;
      if (open) {
        e.preventDefault();
        openTask(open.getAttribute('data-open-task'));
        return;
      }
      var shot = e.target.closest ? e.target.closest('[data-shot]') : null;
      if (shot) openLightbox(Number(shot.getAttribute('data-shot')));
    });
    document.addEventListener('keydown', function (e) {
      if (e.key === 'Escape') {
        if (!$('lightbox').hidden) closeLightbox();
        else if ($('drawer').classList.contains('open')) closeTask();
      }
      if ((e.key === 'Enter' || e.key === ' ') && e.target && e.target.matches &&
          e.target.matches('.shot')) {
        e.preventDefault();
        openLightbox(Number(e.target.getAttribute('data-shot')));
      }
    });
    $('drawer-close').addEventListener('click', closeTask);
    $('scrim').addEventListener('click', closeTask);
    $('lightbox-close').addEventListener('click', closeLightbox);
    $('lightbox').addEventListener('click', function (e) {
      if (e.target === $('lightbox')) closeLightbox();
    });
  }

  function boot() {
    fetch('data.json', { cache: 'no-cache' })
      .then(function (r) { if (!r.ok) throw new Error('HTTP ' + r.status); return r.json(); })
      .then(function (d) {
        data = d;
        try {
          renderSummary();
          renderMap();
          renderPipeline();
          renderFocus();
          renderGates();
          renderCrates();
          renderSpecs();
          renderDevlog();
          renderGallery();
          renderMisc();
          bind();
        } catch (err) {
          console.error(err);
          $('map-grid').insertAdjacentHTML('afterbegin',
            '<div class="empty-note" style="padding:12px">Could not render dashboard: ' + esc(err.message) + '</div>');
        }
      })
      .catch(function (err) {
        $('hero-copy').textContent = 'Could not load data.json (' + err.message + '). Serve this folder over HTTP (e.g. python3 -m http.server) or use the GitHub Pages URL.';
        $('map-grid').innerHTML = '<div class="empty-note" style="padding:12px">data.json failed to load: ' + esc(err.message) + '</div>';
      });
  }
  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', boot);
  else boot();
})();
