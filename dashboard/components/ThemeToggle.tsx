"use client";

import { useEffect } from "react";

function apply(theme: string) {
  document.documentElement.dataset.theme = theme;
}

export function ThemeToggle() {
  useEffect(() => {
    try {
      const saved = localStorage.getItem("theme");
      if (saved) apply(saved);
    } catch {}
  }, []);

  function toggle() {
    const next = document.documentElement.dataset.theme === "light" ? "dark" : "light";
    apply(next);
    try {
      localStorage.setItem("theme", next);
    } catch {}
  }

  return (
    <button onClick={toggle} className="btn" aria-label="Toggle light or dark theme">
      ◐
    </button>
  );
}
