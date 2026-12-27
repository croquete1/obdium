import { createServer } from "node:http";
import { readFile, realpath } from "node:fs/promises";
import { extname, isAbsolute, relative, resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";

const repositoryRoot = fileURLToPath(new URL("../../", import.meta.url));
const frontendRoot = await realpath(resolve(repositoryRoot, "frontend"));
const benchmarkRoot = await realpath(resolve(repositoryRoot, "scripts/benchmarks"));
const benchmarkFiles = new Map([
  [
    "/__benchmark/live-chart-browser.mjs",
    resolve(benchmarkRoot, "live-chart-browser.mjs"),
  ],
  [
    "/__benchmark/live-chart-trace.mjs",
    resolve(benchmarkRoot, "live-chart-trace.mjs"),
  ],
  [
    "/__benchmark/live-chart-parity.csv",
    resolve(benchmarkRoot, "fixtures/live-chart-parity.csv"),
  ],
  [
    "/__benchmark/live-chart-capacity.csv",
    resolve(benchmarkRoot, "fixtures/live-chart-capacity.csv"),
  ],
  [
    "/__benchmark/live-chart-runner.mjs",
    resolve(benchmarkRoot, "live-chart-runner.mjs"),
  ],
  ["/__benchmark/tauri-stub.js", resolve(benchmarkRoot, "tauri-stub.js")],
]);
const mimeTypes = new Map([
  [".css", "text/css; charset=utf-8"],
  [".csv", "text/csv; charset=utf-8"],
  [".html", "text/html; charset=utf-8"],
  [".js", "text/javascript; charset=utf-8"],
  [".json", "application/json; charset=utf-8"],
  [".mjs", "text/javascript; charset=utf-8"],
  [".svg", "image/svg+xml"],
  [".woff", "font/woff"],
  [".woff2", "font/woff2"],
]);

const server = createServer(async (request, response) => {
  if (request.method !== "GET" && request.method !== "HEAD") {
    response.writeHead(405, { Allow: "GET, HEAD" }).end();
    return;
  }

  let url;
  let pathname;
  try {
    url = new URL(request.url ?? "/", "http://127.0.0.1");
    pathname = decodeURIComponent(url.pathname);
  } catch {
    response.writeHead(400).end();
    return;
  }
  const benchmarkMode = pathname === "/" && url.searchParams.get("benchmark") === "1";
  if (pathname === "/favicon.ico") {
    response.writeHead(204, { "Cache-Control": "no-store" }).end();
    return;
  }

  const mappedFile = benchmarkFiles.get(pathname);
  let candidate;
  if (mappedFile) {
    candidate = mappedFile;
  } else {
    candidate = resolve(frontendRoot, `.${pathname === "/" ? "/index.html" : pathname}`);
    const fromFrontend = relative(frontendRoot, candidate);
    if (fromFrontend === ".." || fromFrontend.startsWith(`..${sep}`) || isAbsolute(fromFrontend)) {
      response.writeHead(404).end();
      return;
    }
  }

  try {
    const resolved = await realpath(candidate);
    const allowedRoot = mappedFile ? benchmarkRoot : frontendRoot;
    const fromAllowedRoot = relative(allowedRoot, resolved);
    if (
      fromAllowedRoot === ".."
      || fromAllowedRoot.startsWith(`..${sep}`)
      || isAbsolute(fromAllowedRoot)
    ) {
      response.writeHead(404).end();
      return;
    }
    let contents = await readFile(resolved);
    if (benchmarkMode) {
      const source = contents.toString("utf8");
      if (!source.includes("<head>") || !source.includes("</body>")) {
        response.writeHead(500).end();
        return;
      }
      contents = Buffer.from(
        source
          .replace("<head>", '<head>\n<script src="/__benchmark/tauri-stub.js"></script>')
          .replace("</body>", '<script type="module" src="/__benchmark/live-chart-runner.mjs"></script>\n</body>'),
      );
    }
    const contentType = mimeTypes.get(extname(resolved).toLowerCase()) ?? "application/octet-stream";
    response.writeHead(200, {
      "Cache-Control": "no-store",
      "Content-Length": contents.byteLength,
      "Content-Security-Policy": "default-src 'self'; connect-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; font-src 'self' data:; object-src 'none'; base-uri 'none'",
      "Content-Type": contentType,
      "X-Content-Type-Options": "nosniff",
    });
    response.end(request.method === "HEAD" ? undefined : contents);
  } catch {
    response.writeHead(404).end();
  }
});

server.listen(4173, "127.0.0.1", () => {
  process.stdout.write("Live chart browser benchmark: http://127.0.0.1:4173/\n");
});
