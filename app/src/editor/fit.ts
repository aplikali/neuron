import { useLayoutEffect } from "react";

/** Scales `content` down to fit its box; `key` changes when they mount again. */
export function useFit(
  box: React.RefObject<HTMLDivElement | null>,
  content: React.RefObject<HTMLDivElement | null>,
  key: string,
) {
  useLayoutEffect(() => {
    const outer = box.current;
    const inner = content.current;
    if (!outer || !inner) return;
    const fit = () => {
      inner.style.zoom = "1";
      const scale = Math.min(
        1,
        (outer.clientWidth - 48) / inner.offsetWidth,
        (outer.clientHeight - 8) / inner.offsetHeight,
      );
      inner.style.zoom = String(Math.max(0.4, scale));
    };
    const observer = new ResizeObserver(fit);
    observer.observe(outer);
    observer.observe(inner);
    return () => observer.disconnect();
  }, [box, content, key]);
}
