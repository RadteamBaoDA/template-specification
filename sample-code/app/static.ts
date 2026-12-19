import express, { type Express, type NextFunction, type Request, type Response } from "express";

// Serves the React build. Mount after the API 404 (createApp): unknown /api paths keep their JSON error and never reach the SPA shell.
export function mountStatic(app: Express, distDir: string): void {
  app.use(express.static(distDir, { index: false, fallthrough: true }));
  app.use((req: Request, res: Response, next: NextFunction) => {
    if (req.method !== "GET" && req.method !== "HEAD") return next();
    if (!req.accepts("html")) return next();
    // root keeps dotted parent directories (e.g. .worktrees) out of send()'s dotfile check.
    res.sendFile("index.html", { root: distDir }, (err) => {
      if (err) next(err);
    });
  });
}
