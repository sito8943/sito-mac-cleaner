import { useCallback, useEffect, useRef, useState } from "react";

/**
 * Alto (offsetHeight) de un elemento, al día cuando cambia de tamaño.
 * Devuelve un callback ref: sirve aunque el elemento aparezca más tarde.
 */
export function useElementHeight<T extends HTMLElement>() {
  const [height, setHeight] = useState(0);
  const observerRef = useRef<ResizeObserver | null>(null);

  const ref = useCallback((el: T | null) => {
    observerRef.current?.disconnect();
    observerRef.current = null;
    if (!el) return;
    const observer = new ResizeObserver(() => setHeight(el.offsetHeight));
    observer.observe(el);
    observerRef.current = observer;
    setHeight(el.offsetHeight);
  }, []);

  useEffect(() => () => observerRef.current?.disconnect(), []);

  return [ref, height] as const;
}
