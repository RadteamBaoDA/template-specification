import type { IncomingMessage, Server, ServerResponse } from "node:http";
import express, { type Express, type NextFunction, type Request, type Response } from "express";

// Serves the React build. Mounted after API routing: unknown /api paths keep their JSON error and never get the SPA shell.
export function mountStatic(app: Express, distDir: string): void {
  app.use(express.static(distDir, { index: false, fallthrough: true }));
  app.use("/api", (_req: Request, res: Response) => {
    res.status(404).json({ error: "not_found" });
  });
  app.use((req: Request, res: Response, next: NextFunction) => {
    if (req.method !== "GET" && req.method !== "HEAD") return next();
    if (!req.accepts("html")) return next();
    // root keeps dotted parent directories (e.g. .worktrees) out of send()'s dotfile check.
    res.sendFile("index.html", { root: distDir }, (err) => {
      if (err) next(err);
    });
  });
}

// For a server whose express app is already built (scripts/e2e.ts), put the SPA in front of it without touching the app:
// /api requests keep the original listeners unchanged, everything else goes to the static handler.
export function serveStaticOn(server: Server, distDir: string): void {
  const staticApp = express();
  mountStatic(staticApp, distDir);
  const apiListeners = server.listeners("request") as ((req: IncomingMessage, res: ServerResponse) => void)[];
  server.removeAllListeners("request");
  server.on("request", (req: IncomingMessage, res: ServerResponse) => {
    if (/^\/api(\/|\?|$)/.test(req.url ?? "")) {
      for (const listener of apiListeners) listener.call(server, req, res);
      return;
    }
    staticApp(req as Request, res as Response, () => {
      res.statusCode = 404;
      res.end();
    });
  });
}
