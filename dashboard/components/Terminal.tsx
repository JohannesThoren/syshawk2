"use client";

import { useEffect, useRef } from "react";
import { Terminal as XTerm } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import "@xterm/xterm/css/xterm.css";
import { apiBase } from "@/lib/api";

export function Terminal({ probeId, onClose }: { probeId: string; onClose: () => void }) {
  const containerRef = useRef<HTMLDivElement>(null);
  const wrapperRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!containerRef.current) return;

    // xterm.js measures glyph width using this string directly (via Canvas/
    // DOM), which does NOT resolve CSS custom properties like var(...) the
    // way normal stylesheet rules do. Resolve the actual generated font
    // family name ourselves so the terminal's column math matches what's
    // really rendered - a mismatch here is exactly what causes text to
    // drift past the visible width.
    const resolvedMonoFont =
      getComputedStyle(document.documentElement)
        .getPropertyValue("--font-mono")
        .trim() || "monospace";

    const term = new XTerm({
      convertEol: true,
      fontFamily: `${resolvedMonoFont}, monospace`,
      fontSize: 13,
      theme: {
        background: "#0f1319",
        foreground: "#e6ecf3",
        cursor: "#3ecf8e",
      },
    });
    const fit = new FitAddon();
    term.loadAddon(fit);
    term.open(containerRef.current);

    // `fixed inset-0` sizes against the layout viewport, which on mobile
    // Safari/Chrome does NOT shrink when the on-screen keyboard appears -
    // only the *visual* viewport does. Without this, the terminal fits
    // itself to the full (keyboard-covered) height, so the bottom rows -
    // exactly where you're typing - end up hidden behind the keyboard
    // with no way to scroll to them. window.visualViewport tracks the
    // actually-visible area; sync the wrapper's real size/position to it.
    const syncToVisualViewport = () => {
      const vv = window.visualViewport;
      if (!vv || !wrapperRef.current) return;
      wrapperRef.current.style.height = `${vv.height}px`;
      wrapperRef.current.style.top = `${vv.offsetTop}px`;
      fit.fit();
      if (ws.readyState === WebSocket.OPEN) {
        ws.send(JSON.stringify({ type: "resize", cols: term.cols, rows: term.rows }));
      }
    };

    fit.fit();

    const wsBase = apiBase().replace(/^http/, "ws");
    const ws = new WebSocket(`${wsBase}/api/probes/${probeId}/terminal`);
    ws.binaryType = "arraybuffer";

    // The self-hosted IBM Plex Mono file may still be loading when fit()
    // first runs, so xterm's initial column/row math is based on a
    // fallback font's metrics. Refit once the real font is actually
    // active so the grid matches what's on screen.
    document.fonts.ready.then(() => {
      fit.fit();
      term.refresh(0, term.rows - 1);
      if (ws.readyState === WebSocket.OPEN) {
        ws.send(JSON.stringify({ type: "resize", cols: term.cols, rows: term.rows }));
      }
    });

    ws.onopen = () => {
      term.writeln("connected.\r\n");
      // The PTY starts at a hardcoded 80x24 on the server side - resize it
      // to the real dimensions immediately rather than waiting for the
      // user to trigger a resize event.
      ws.send(JSON.stringify({ type: "resize", cols: term.cols, rows: term.rows }));
    };
    ws.onmessage = (evt) => {
      if (typeof evt.data === "string") {
        term.write(evt.data);
      } else {
        term.write(new Uint8Array(evt.data));
      }
    };
    ws.onclose = () => term.writeln("\r\n\r\n[session closed]");
    ws.onerror = () => term.writeln("\r\n\r\n[connection error]");

    term.onData((data) => {
      if (ws.readyState === WebSocket.OPEN) {
        ws.send(new TextEncoder().encode(data));
      }
    });

    const resizeObserver = new ResizeObserver(() => {
      fit.fit();
      if (ws.readyState === WebSocket.OPEN) {
        ws.send(
          JSON.stringify({ type: "resize", cols: term.cols, rows: term.rows })
        );
      }
    });
    resizeObserver.observe(containerRef.current);

    window.visualViewport?.addEventListener("resize", syncToVisualViewport);
    window.visualViewport?.addEventListener("scroll", syncToVisualViewport);
    syncToVisualViewport();

    return () => {
      resizeObserver.disconnect();
      window.visualViewport?.removeEventListener("resize", syncToVisualViewport);
      window.visualViewport?.removeEventListener("scroll", syncToVisualViewport);
      ws.close();
      term.dispose();
    };
  }, [probeId]);

  return (
    <div
      ref={wrapperRef}
      className="fixed inset-x-0 top-0 z-50 flex flex-col bg-black/70 backdrop-blur-sm"
      style={{ height: "100dvh" }}
    >
      <div className="flex items-center justify-between px-4 py-2 bg-[var(--surface)] border-b border-[var(--border)]">
        <span className="text-sm font-mono text-[var(--text-muted)]">
          terminal
        </span>
        <button
          onClick={onClose}
          className="text-xs px-2 py-1 rounded border border-[var(--border)] text-[var(--text-muted)] hover:text-[var(--text)]"
        >
          Close
        </button>
      </div>
      <div className="flex-1 p-3 bg-[#0f1319] overflow-hidden" ref={containerRef} />
    </div>
  );
}
