(() => {
  const root = document.documentElement;
  const reducedMotion = window.matchMedia('(prefers-reduced-motion: reduce)').matches;

  if (!reducedMotion) {
    root.classList.add('js-motion');
    requestAnimationFrame(() => {
      root.classList.add('js-loaded');
    });

    const revealNodes = Array.from(document.querySelectorAll('[data-reveal]'));
    if ('IntersectionObserver' in window && revealNodes.length > 0) {
      const observer = new IntersectionObserver(
        (entries) => {
          for (const entry of entries) {
            if (!entry.isIntersecting) continue;
            entry.target.classList.add('is-visible');
            observer.unobserve(entry.target);
          }
        },
        { rootMargin: '0px 0px -6% 0px', threshold: 0.05 },
      );

      for (const node of revealNodes) {
        const rect = node.getBoundingClientRect();
        if (rect.top < window.innerHeight * 0.96) {
          node.classList.add('is-visible');
        } else {
          observer.observe(node);
        }
      }
    } else {
      for (const node of revealNodes) {
        node.classList.add('is-visible');
      }
    }

    const blade = document.querySelector('.hero-blade');
    if (blade) {
      let ticking = false;
      const updateBlade = () => {
        ticking = false;
        const y = Math.min(window.scrollY, 900);
        const shift = (y * 0.06).toFixed(1);
        const scale = (1 + y * 0.00008).toFixed(4);
        blade.style.transform = `translate3d(0, ${shift}px, 0) scale(${scale})`;
      };
      window.addEventListener(
        'scroll',
        () => {
          if (!ticking) {
            ticking = true;
            requestAnimationFrame(updateBlade);
          }
        },
        { passive: true },
      );
    }
  }

  // Interactive benchmark slider ("Figure set by a slider")
  const slider = document.getElementById('repo-size-slider');
  const fileCountOut = document.getElementById('repo-size-value');
  const figureNumber = document.getElementById('bench-figure-number');
  const figureUnit = document.getElementById('bench-figure-unit');
  const figureNote = document.getElementById('bench-figure-note');
  const presetButtons = Array.from(document.querySelectorAll('[data-fixture-files]'));

  const fixtures = [
    { files: 2456, ms: 154, knipMs: 900, name: 'renovatebot/renovate' },
    { files: 8358, ms: 833, knipMs: 9510, name: 'grafana/grafana' },
    { files: 9398, ms: 1110, knipMs: 4220, name: 'microsoft/vscode' },
    { files: 90931, ms: 13610, knipMs: 43040, name: 'elastic/kibana' },
  ];

  function formatDuration(ms) {
    if (ms < 1000) {
      return { value: String(Math.round(ms)), unit: 'ms' };
    }
    return { value: (ms / 1000).toFixed(2), unit: 's' };
  }

  function estimateForFiles(files) {
    const exact = fixtures.find((item) => item.files === files);
    if (exact) {
      return {
        ms: exact.ms,
        knipMs: exact.knipMs,
        label: `Measured on ${exact.name} (${exact.files.toLocaleString('en-US')} files) vs Knip at ${
          exact.knipMs < 1000 ? `${exact.knipMs}ms` : `${(exact.knipMs / 1000).toFixed(2)}s`
        } (${(exact.knipMs / exact.ms).toFixed(1)}x faster).`,
      };
    }

    let low = fixtures[0];
    let high = fixtures[fixtures.length - 1];
    for (let i = 0; i < fixtures.length - 1; i += 1) {
      if (files >= fixtures[i].files && files <= fixtures[i + 1].files) {
        low = fixtures[i];
        high = fixtures[i + 1];
        break;
      }
    }
    const span = Math.max(1, high.files - low.files);
    const ratio = (files - low.files) / span;
    const ms = low.ms + (high.ms - low.ms) * ratio;
    const knipMs = low.knipMs + (high.knipMs - low.knipMs) * ratio;
    return {
      ms,
      knipMs,
      label: `Interpolated from pinned Bazel benchmarks (${low.name} to ${high.name}); Knip projects to ${
        knipMs < 1000 ? `${Math.round(knipMs)}ms` : `${(knipMs / 1000).toFixed(2)}s`
      } (~${(knipMs / ms).toFixed(1)}x faster).`,
    };
  }

  function renderSlider(files) {
    if (!slider || !fileCountOut || !figureNumber || !figureUnit || !figureNote) return;
    const clamped = Math.max(2456, Math.min(90931, Number(files) || 9398));
    slider.value = String(clamped);
    fileCountOut.textContent = `${clamped.toLocaleString('en-US')} files`;
    const est = estimateForFiles(clamped);
    const formatted = formatDuration(est.ms);
    figureNumber.textContent = formatted.value;
    figureUnit.textContent = formatted.unit;
    figureNote.textContent = est.label;

    for (const btn of presetButtons) {
      const target = Number(btn.getAttribute('data-fixture-files'));
      btn.setAttribute('aria-pressed', target === clamped ? 'true' : 'false');
    }
  }

  if (slider) {
    slider.addEventListener('input', (event) => {
      renderSlider(event.target.value);
    });
    for (const btn of presetButtons) {
      btn.addEventListener('click', () => {
        renderSlider(btn.getAttribute('data-fixture-files'));
      });
    }
  }

  // Interactive CTA starter dialog ("First step, already open")
  const entryInput = document.getElementById('starter-entry-input');
  const modeButtons = Array.from(document.querySelectorAll('[data-starter-mode]'));
  const commandOut = document.getElementById('starter-command-preview');
  const copyButton = document.getElementById('starter-copy-btn');
  let activeMode = 'ci';

  function updateStarter() {
    if (!entryInput || !commandOut) return;
    const entry = entryInput.value.trim() || 'src/index.ts';
    const flag = activeMode === 'fix' ? '--fix --json' : '--json';
    commandOut.textContent = `npx codescythe ${flag} --entry "${entry}"`;
  }

  if (entryInput && commandOut) {
    entryInput.addEventListener('input', updateStarter);
    for (const btn of modeButtons) {
      btn.addEventListener('click', () => {
        activeMode = btn.getAttribute('data-starter-mode') || 'ci';
        for (const other of modeButtons) {
          other.setAttribute('aria-pressed', other === btn ? 'true' : 'false');
        }
        updateStarter();
      });
    }
    if (copyButton) {
      copyButton.addEventListener('click', async () => {
        const text = commandOut.textContent || '';
        try {
          await navigator.clipboard.writeText(text);
          copyButton.textContent = 'Copied command';
          window.setTimeout(() => {
            copyButton.textContent = 'Copy command';
          }, 1800);
        } catch {
          copyButton.textContent = 'Select command above';
          window.setTimeout(() => {
            copyButton.textContent = 'Copy command';
          }, 1800);
        }
      });
    }
  }

  // Interior docs: framed code block copy button
  async function copyText(text) {
    if (navigator.clipboard && typeof navigator.clipboard.writeText === 'function') {
      try {
        await navigator.clipboard.writeText(text);
        return true;
      } catch {
        // Fall through to execCommand fallback
      }
    }
    try {
      const area = document.createElement('textarea');
      area.value = text;
      area.setAttribute('readonly', '');
      area.style.position = 'fixed';
      area.style.opacity = '0';
      document.body.appendChild(area);
      area.select();
      const ok = document.execCommand('copy');
      document.body.removeChild(area);
      return ok;
    } catch {
      return false;
    }
  }

  const codeCopyButtons = Array.from(document.querySelectorAll('[data-copy-code]'));
  for (const btn of codeCopyButtons) {
    let resetTimer = 0;
    btn.addEventListener('click', async () => {
      const frame = btn.closest('.code-frame');
      const code = frame ? frame.querySelector('pre code') : null;
      const snippet = code ? code.textContent || '' : '';
      if (!snippet) return;
      const copied = await copyText(snippet);
      window.clearTimeout(resetTimer);
      btn.textContent = copied ? 'Copied' : 'Select code';
      btn.setAttribute('data-copied', copied ? 'true' : 'false');
      resetTimer = window.setTimeout(() => {
        btn.textContent = 'Copy';
        btn.removeAttribute('data-copied');
      }, 1800);
    });
  }

  // Interior docs: lightweight IntersectionObserver TOC scrollspy
  const tocLinks = Array.from(document.querySelectorAll('.page-toc a[href^="#"]'));
  if (tocLinks.length > 0 && typeof IntersectionObserver === 'function') {
    const linkById = new Map();
    const sections = [];
    for (const link of tocLinks) {
      const id = (link.getAttribute('href') || '').slice(1);
      const section = id ? document.getElementById(id) : null;
      if (section) {
        linkById.set(id, link);
        sections.push(section);
      }
    }

    function setActiveToc(activeId) {
      for (const link of tocLinks) {
        const isCurrent = link.getAttribute('href') === `#${activeId}`;
        link.classList.toggle('active', isCurrent);
        if (isCurrent) {
          link.setAttribute('aria-current', 'location');
        } else {
          link.removeAttribute('aria-current');
        }
      }
    }

    if (sections.length > 0) {
      const visibleIds = new Set();
      const spy = new IntersectionObserver(
        (entries) => {
          for (const entry of entries) {
            if (entry.isIntersecting) {
              visibleIds.add(entry.target.id);
            } else {
              visibleIds.delete(entry.target.id);
            }
          }
          for (const section of sections) {
            if (visibleIds.has(section.id)) {
              setActiveToc(section.id);
              break;
            }
          }
        },
        { rootMargin: '-12% 0px -68% 0px', threshold: 0 },
      );

      for (const section of sections) {
        spy.observe(section);
      }
    }
  }
})();
