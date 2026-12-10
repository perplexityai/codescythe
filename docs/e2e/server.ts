import { createReadStream, existsSync, statSync } from 'node:fs';
import { createServer } from 'node:http';
import type { AddressInfo } from 'node:net';
import path from 'node:path';

type ServerContext = {
  root: string;
  inputs: string;
  cache: string;
  host: string;
};

type RunningServer = {
  url: string;
  close: () => Promise<void>;
};

const CONTENT_TYPES: Record<string, string> = {
  '.css': 'text/css; charset=utf-8',
  '.html': 'text/html; charset=utf-8',
  '.js': 'text/javascript; charset=utf-8',
  '.json': 'application/json; charset=utf-8',
  '.png': 'image/png',
  '.svg': 'image/svg+xml',
  '.txt': 'text/plain; charset=utf-8',
};

function resolveFile(publicDir: string, requestUrl: string | undefined): string | undefined {
  const url = new URL(requestUrl ?? '/', 'http://127.0.0.1');
  const pathname = decodeURIComponent(url.pathname);
  const normalized = path.normalize(pathname).replace(/^(\.\.(\/|\\|$))+/, '');
  let filePath = path.resolve(
    publicDir,
    `.${normalized.startsWith('/') ? normalized : `/${normalized}`}`,
  );

  if (filePath !== publicDir && !filePath.startsWith(`${publicDir}${path.sep}`)) {
    return undefined;
  }

  if (existsSync(filePath) && statSync(filePath).isDirectory()) {
    filePath = path.join(filePath, 'index.html');
  } else if (!existsSync(filePath) && path.extname(filePath) === '') {
    filePath = path.join(filePath, 'index.html');
  }

  if (!filePath.startsWith(`${publicDir}${path.sep}`)) {
    return undefined;
  }

  if (!existsSync(filePath) || statSync(filePath).isDirectory()) {
    return undefined;
  }

  return filePath;
}

export default async function start(context: ServerContext): Promise<RunningServer> {
  const publicDir = path.resolve(context.root, 'public');
  if (!existsSync(publicDir)) {
    throw new Error(`Built docs directory not found at ${publicDir}`);
  }

  const server = createServer((req, res) => {
    const filePath = resolveFile(publicDir, req.url);
    if (!filePath) {
      res.writeHead(404, { 'content-type': 'text/plain; charset=utf-8' });
      res.end('Not found\n');
      return;
    }

    res.writeHead(200, {
      'cache-control': 'no-store',
      'content-type': CONTENT_TYPES[path.extname(filePath)] ?? 'application/octet-stream',
    });
    createReadStream(filePath).pipe(res);
  });

  await new Promise<void>((resolve, reject) => {
    server.once('error', reject);
    server.listen(0, context.host, () => resolve());
  });

  const address = server.address() as AddressInfo | null;
  if (!address || typeof address === 'string') {
    throw new Error('Failed to bind docs E2E static server');
  }

  return {
    url: `http://${context.host}:${address.port}/`,
    close: () =>
      new Promise<void>((resolve, reject) => {
        server.close((err) => (err ? reject(err) : resolve()));
      }),
  };
}
