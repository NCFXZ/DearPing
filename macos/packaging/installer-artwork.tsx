import React from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { IconChevronRight } from "../../shared/ui/src/components/Icons";

export function renderInstaller(tokens: string): string {
  return "<!doctype html>" + renderToStaticMarkup(
    <html data-theme="light">
      <head>
        <meta charSet="utf-8" />
        <meta httpEquiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'" />
        <style dangerouslySetInnerHTML={{ __html: tokens }} />
        <style dangerouslySetInnerHTML={{ __html: `
          :root { color-scheme: light; }
          * { box-sizing: border-box; }
          html, body { margin: 0; width: var(--installer-width); height: var(--installer-height); overflow: hidden; }
          body { position: relative; background: var(--bg-surface); }
          .drag-card {
            position: absolute;
            inset: var(--sp-24) var(--sp-24) calc(var(--sp-24) + var(--sp-32));
            border-radius: var(--radius-sheet);
            background: var(--bg-card);
            box-shadow: var(--shadow-card);
          }
          .slot, .arrow { position: absolute; top: var(--installer-icon-y); transform: translate(-50%, -50%); }
          .slot { width: var(--installer-icon-size); height: var(--installer-icon-size); }
          #app-slot { left: var(--installer-icon-x); }
          #applications-slot { left: var(--installer-target-x); }
          .route {
            position: absolute;
            top: var(--installer-icon-y);
            left: calc(var(--installer-icon-x) + var(--installer-icon-size) / 2 + var(--sp-12));
            right: calc(var(--installer-width) - var(--installer-target-x) + var(--installer-icon-size) / 2 + var(--sp-12));
            height: var(--sp-2);
            transform: translateY(-50%);
            border-radius: var(--radius-pill);
            background: linear-gradient(to right, var(--accent-tint), var(--accent-border), var(--accent-tint));
          }
          .arrow {
            left: calc((var(--installer-icon-x) + var(--installer-target-x)) / 2);
            width: var(--h-md); height: var(--h-md);
            display: grid; place-items: center;
            border-radius: var(--radius-pill);
            color: var(--text-on-accent); background: var(--accent-fill);
            box-shadow: var(--shadow-primary);
          }
          .arrow svg { width: var(--h-badge); height: var(--h-badge); }
        ` }} />
      </head>
      <body aria-hidden="true">
        <div className="drag-card" />
        <div id="app-slot" className="slot" />
        <div id="applications-slot" className="slot" />
        <div className="route" />
        <div className="arrow"><IconChevronRight /></div>
      </body>
    </html>,
  );
}
