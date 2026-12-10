import { expect, type Page, test } from '@playwright/test';

async function stubExternalFonts(page: Page) {
  await page.route(/^https:\/\/fonts\.(googleapis|gstatic)\.com\//, (route) =>
    route.fulfill({
      status: 200,
      contentType: 'text/css; charset=utf-8',
      body: '',
    }),
  );
}

function trackPageHealth(page: Page) {
  const consoleErrors: string[] = [];
  const pageErrors: string[] = [];
  const failedSameOrigin: string[] = [];

  page.on('console', (msg) => {
    if (msg.type() === 'error') {
      consoleErrors.push(msg.text());
    }
  });
  page.on('pageerror', (err) => {
    pageErrors.push(err.message);
  });
  page.on('response', (res) => {
    const url = new URL(res.url());
    if ((url.hostname === '127.0.0.1' || url.hostname === 'localhost') && res.status() >= 400) {
      failedSameOrigin.push(`${res.status()} ${url.pathname}`);
    }
  });
  page.on('requestfailed', (req) => {
    const url = new URL(req.url());
    if (url.hostname === '127.0.0.1' || url.hostname === 'localhost') {
      failedSameOrigin.push(`FAILED ${url.pathname}: ${req.failure()?.errorText ?? 'unknown'}`);
    }
  });

  return { consoleErrors, pageErrors, failedSameOrigin };
}

test('home page renders hero, primary CTA, and all six guide specimen tiles cleanly', async ({ page }) => {
  await stubExternalFonts(page);
  const health = trackPageHealth(page);

  const response = await page.goto('./', { waitUntil: 'networkidle' });
  expect(response?.status()).toBe(200);

  await expect(page.locator('#hero-title')).toHaveText(/Cut dead\s*TypeScript\./);

  const primaryCta = page.locator('.hero-actions a.motif-button');
  await expect(primaryCta).toHaveText('Start with Codescythe');
  await expect(primaryCta).toHaveAttribute('href', './getting-started/');

  const expectedGuides = [
    'Getting Started',
    'Dependency Queries',
    'Configuration',
    'Features',
    'Reports',
    'Troubleshooting',
  ];
  const specimenTitles = page.locator('.specimens-grid .specimen-title');
  await expect(specimenTitles).toHaveCount(expectedGuides.length);
  await expect(specimenTitles).toHaveText(expectedGuides);

  const loadedImages = await page.locator('img').evaluateAll((imgs) =>
    imgs.map((img) => {
      const el = img as HTMLImageElement;
      return {
        src: el.getAttribute('src'),
        complete: el.complete,
        naturalWidth: el.naturalWidth,
      };
    }),
  );
  expect(loadedImages.length).toBeGreaterThan(0);
  for (const img of loadedImages) {
    expect(img.complete, `image ${img.src} should finish loading`).toBe(true);
    expect(img.naturalWidth, `image ${img.src} should have non-zero width`).toBeGreaterThan(0);
  }

  expect(health.consoleErrors).toEqual([]);
  expect(health.pageErrors).toEqual([]);
  expect(health.failedSameOrigin).toEqual([]);
});

test('interactive benchmark slider and presets update figures and comparison notes', async ({ page }) => {
  await stubExternalFonts(page);
  const health = trackPageHealth(page);

  await page.goto('./', { waitUntil: 'networkidle' });

  const fileCount = page.locator('#repo-size-value');
  const figureNumber = page.locator('#bench-figure-number');
  const figureUnit = page.locator('#bench-figure-unit');
  const figureNote = page.locator('#bench-figure-note');

  // Initial default state: vscode (9,398 files, 1.11s)
  await expect(fileCount).toHaveText('9,398 files');
  await expect(figureNumber).toHaveText('1.11');
  await expect(figureUnit).toHaveText('s');
  await expect(figureNote).toContainText('microsoft/vscode');

  const presets = [
    {
      files: '2456',
      expectedFiles: '2,456 files',
      expectedNumber: '154',
      expectedUnit: 'ms',
      expectedRepo: 'renovatebot/renovate',
    },
    {
      files: '8358',
      expectedFiles: '8,358 files',
      expectedNumber: '833',
      expectedUnit: 'ms',
      expectedRepo: 'grafana/grafana',
    },
    {
      files: '90931',
      expectedFiles: '90,931 files',
      expectedNumber: '13.61',
      expectedUnit: 's',
      expectedRepo: 'elastic/kibana',
    },
    {
      files: '9398',
      expectedFiles: '9,398 files',
      expectedNumber: '1.11',
      expectedUnit: 's',
      expectedRepo: 'microsoft/vscode',
    },
  ];

  for (const preset of presets) {
    const button = page.locator(`button[data-fixture-files="${preset.files}"]`);
    await button.click();
    await expect(button).toHaveAttribute('aria-pressed', 'true');
    await expect(fileCount).toHaveText(preset.expectedFiles);
    await expect(figureNumber).toHaveText(preset.expectedNumber);
    await expect(figureUnit).toHaveText(preset.expectedUnit);
    await expect(figureNote).toContainText(preset.expectedRepo);
  }

  // Test interpolated slider value between grafana (8,358) and vscode (9,398)
  const slider = page.locator('#repo-size-slider');
  await slider.fill('50000');
  await expect(fileCount).toHaveText('50,000 files');
  await expect(figureUnit).toHaveText('s');
  await expect(figureNote).toContainText('Interpolated from pinned Bazel benchmarks');

  expect(health.consoleErrors).toEqual([]);
  expect(health.pageErrors).toEqual([]);
  expect(health.failedSameOrigin).toEqual([]);
});

test('interactive first-command builder updates CLI command for entry glob and mode toggles', async ({ page }) => {
  await stubExternalFonts(page);
  const health = trackPageHealth(page);

  await page.goto('./', { waitUntil: 'networkidle' });

  const entryInput = page.locator('#starter-entry-input');
  const commandOut = page.locator('#starter-command-preview');
  const ciButton = page.locator('button[data-starter-mode="ci"]');
  const fixButton = page.locator('button[data-starter-mode="fix"]');

  await expect(commandOut).toHaveText('npx codescythe --json --entry "src/index.ts"');
  await expect(ciButton).toHaveAttribute('aria-pressed', 'true');
  await expect(fixButton).toHaveAttribute('aria-pressed', 'false');

  await entryInput.fill('app/main.ts');
  await expect(commandOut).toHaveText('npx codescythe --json --entry "app/main.ts"');

  await fixButton.click();
  await expect(fixButton).toHaveAttribute('aria-pressed', 'true');
  await expect(ciButton).toHaveAttribute('aria-pressed', 'false');
  await expect(commandOut).toHaveText('npx codescythe --fix --json --entry "app/main.ts"');

  await ciButton.click();
  await expect(ciButton).toHaveAttribute('aria-pressed', 'true');
  await expect(fixButton).toHaveAttribute('aria-pressed', 'false');
  await expect(commandOut).toHaveText('npx codescythe --json --entry "app/main.ts"');

  expect(health.consoleErrors).toEqual([]);
  expect(health.pageErrors).toEqual([]);
  expect(health.failedSameOrigin).toEqual([]);
});

test('navigation to interior docs pages renders sidebar, headings, code blocks, benchmarks, and SVG diagrams', async ({
  page,
}) => {
  await stubExternalFonts(page);
  const health = trackPageHealth(page);

  await page.goto('./', { waitUntil: 'networkidle' });

  // Navigate to Getting Started via primary CTA
  await page.locator('.hero-actions a.motif-button').click();
  await expect(page).toHaveURL(/\/getting-started\/$/);
  await expect(page.locator('.doc-sidebar')).toBeVisible();
  await expect(page.locator('.doc-content h1')).toHaveText('Getting Started');
  expect(await page.locator('.doc-content pre code').count()).toBeGreaterThan(0);

  // Navigate to Performance via sidebar
  await page.locator('.doc-sidebar nav a', { hasText: 'Performance' }).click();
  await expect(page).toHaveURL(/\/performance\/$/);
  await expect(page.locator('.doc-content h1')).toHaveText('Performance');
  expect(await page.locator('.doc-content pre code').count()).toBeGreaterThan(0);

  const benchmarkPanel = page.locator('.benchmark-panel');
  await expect(benchmarkPanel).toBeVisible();
  const expectedBenchmarks = [
    { repo: 'microsoft/vscode', codescythe: '1.11s' },
    { repo: 'grafana/grafana', codescythe: '833ms' },
    { repo: 'elastic/kibana', codescythe: '13.61s' },
    { repo: 'renovatebot/renovate', codescythe: '154ms' },
  ];
  const rows = benchmarkPanel.locator('.benchmark-row');
  await expect(rows).toHaveCount(expectedBenchmarks.length);
  for (let i = 0; i < expectedBenchmarks.length; i += 1) {
    await expect(rows.nth(i).locator('.fixture')).toHaveText(expectedBenchmarks[i].repo);
    await expect(rows.nth(i).locator('.bar.codescythe')).toHaveText(expectedBenchmarks[i].codescythe);
  }

  // Navigate to Dependency Queries via sidebar and verify all SVG diagrams load
  await page.locator('.doc-sidebar nav a', { hasText: 'Dependency Queries' }).click();
  await expect(page).toHaveURL(/\/queries\/$/);
  await expect(page.locator('.doc-content h1')).toHaveText('Dependency Queries');
  expect(await page.locator('.doc-content pre code').count()).toBeGreaterThan(0);

  const svgImages = await page.locator('.doc-content img[src$=".svg"]').evaluateAll((imgs) =>
    imgs.map((img) => {
      const el = img as HTMLImageElement;
      return {
        src: el.getAttribute('src'),
        complete: el.complete,
        naturalWidth: el.naturalWidth,
      };
    }),
  );
  expect(svgImages.length).toBeGreaterThanOrEqual(4);
  for (const svg of svgImages) {
    expect(svg.complete, `SVG ${svg.src} should finish loading`).toBe(true);
    expect(svg.naturalWidth, `SVG ${svg.src} should render with non-zero width`).toBeGreaterThan(0);
  }

  expect(health.consoleErrors).toEqual([]);
  expect(health.pageErrors).toEqual([]);
  expect(health.failedSameOrigin).toEqual([]);
});

test('all internal links and static assets respond with HTTP 200', async ({ page, request }) => {
  await stubExternalFonts(page);
  await page.goto('./', { waitUntil: 'networkidle' });

  const origin = new URL(page.url()).origin;
  const visited = new Set<string>();
  const pagesToCheck = [
    './',
    './getting-started/',
    './configuration/',
    './features/',
    './queries/',
    './reports/',
    './troubleshooting/',
    './performance/',
  ];

  const assetsToCheck = new Set<string>();

  for (const relPath of pagesToCheck) {
    const pageUrl = new URL(relPath, `${origin}/`).toString();
    const res = await request.get(pageUrl);
    expect(res.status(), `GET ${pageUrl} should return 200`).toBe(200);
    visited.add(pageUrl);

    await page.goto(pageUrl, { waitUntil: 'domcontentloaded' });
    const urls = await page.evaluate(() => {
      const collected: string[] = [];
      for (const el of document.querySelectorAll('a[href], link[href], script[src], img[src]')) {
        const attr = el.getAttribute('href') ?? el.getAttribute('src');
        if (!attr || attr.startsWith('#') || attr.startsWith('mailto:')) continue;
        try {
          const resolved = new URL(attr, document.baseURI);
          if (resolved.origin === window.location.origin) {
            resolved.hash = '';
            collected.push(resolved.toString());
          }
        } catch {
          // ignore malformed URLs
        }
      }
      return collected;
    });
    for (const url of urls) {
      assetsToCheck.add(url);
    }
  }

  expect(assetsToCheck.size).toBeGreaterThan(10);
  for (const url of assetsToCheck) {
    if (visited.has(url)) continue;
    const res = await request.get(url);
    expect(res.status(), `GET ${url} should return 200`).toBe(200);
    visited.add(url);
  }
});

test('interior doc pages render hero band, code copy button, and prev/next navigation', async ({ page }) => {
  await stubExternalFonts(page);
  const health = trackPageHealth(page);

  await page.goto('./getting-started/', { waitUntil: 'networkidle' });

  await expect(page.locator('.doc-hero')).toBeVisible();
  await expect(page.locator('.doc-hero .doc-kicker')).toHaveText('01 / GUIDE');
  expect(await page.locator('.doc-hero-jumps a').count()).toBeGreaterThanOrEqual(4);
  expect(await page.locator('.doc-sidebar .sidebar-group-title').allTextContents()).toEqual(['Guides', 'Reference']);

  const firstCopyBtn = page.locator('.code-frame [data-copy-code]').first();
  await expect(firstCopyBtn).toBeVisible();
  await expect(firstCopyBtn).toHaveText('Copy');
  await firstCopyBtn.click();
  await expect(firstCopyBtn).toHaveText('Copied');

  const nextCard = page.locator('.doc-pager-card.is-next');
  await expect(nextCard).toBeVisible();
  await expect(nextCard).toContainText('Configuration');
  await nextCard.click();
  await expect(page).toHaveURL(/\/configuration\/$/);
  await expect(page.locator('.doc-hero .doc-kicker')).toHaveText('02 / GUIDE');

  const prevCard = page.locator('.doc-pager-card.is-prev');
  await expect(prevCard).toBeVisible();
  await expect(prevCard).toContainText('Getting Started');
  await prevCard.click();
  await expect(page).toHaveURL(/\/getting-started\/$/);

  expect(health.consoleErrors).toEqual([]);
  expect(health.pageErrors).toEqual([]);
  expect(health.failedSameOrigin).toEqual([]);
});

test('interior doc pages have zero horizontal overflow on desktop and mobile', async ({ page }) => {
  await stubExternalFonts(page);

  const routes = ['./getting-started/', './queries/', './performance/'];
  const viewports = [
    { name: 'desktop', width: 1440, height: 900 },
    { name: 'mobile', width: 390, height: 844 },
  ];

  for (const vp of viewports) {
    await page.setViewportSize({ width: vp.width, height: vp.height });
    for (const route of routes) {
      await page.goto(route, { waitUntil: 'networkidle' });
      const metrics = await page.evaluate(() => ({
        scrollWidth: document.documentElement.scrollWidth,
        innerWidth: window.innerWidth,
      }));
      expect(
        metrics.scrollWidth,
        `${route} at ${vp.name} (${vp.width}px) should not overflow horizontally`,
      ).toBeLessThanOrEqual(metrics.innerWidth);
    }
  }
});
