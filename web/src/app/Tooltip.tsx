import { useEffect, useRef } from 'react';

/** How long the pointer rests on an element before its hint shows. */
const restMs = 400;
/** After a hint hides, how long another one shows at once. */
const followMs = 300;
/** The space between an element and its hint, and between a hint and the edge of the window. */
const gap = 6,
  margin = 8;

/** The element whose hint applies at `target`, with its hint moved from `title` to `data-tip`. */
function hinted(target: EventTarget | null): HTMLElement | SVGElement | undefined {
  if (!(target instanceof Element)) return undefined;
  const element = target.closest<HTMLElement | SVGElement>('[title], [data-tip]');
  if (!element) return undefined;
  const title = element.getAttribute('title');
  if (title !== null) {
    // Without `title` the browser shows no tooltip of its own; a later `title` from the page is the newer text.
    element.removeAttribute('title');
    if (title.trim()) element.dataset.tip = title;
    else delete element.dataset.tip;
    if (title.trim() && !element.hasAttribute('aria-label') && !element.textContent?.trim())
      element.setAttribute('aria-label', title);
  }
  return element.dataset.tip ? element : undefined;
}

/**
 * The console's hover hints. Pages write `title`; this shows it in the console's colours in place of the browser's
 * tooltip, for the pointer and for keyboard focus. Mounted once.
 */
export function Tooltip() {
  const layer = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const tip = layer.current;
    if (!tip) return;
    let anchor: Element | undefined,
      pending: Element | undefined,
      timer = 0,
      hiddenAt = 0;
    const place = (element: Element) => {
      const box = element.getBoundingClientRect();
      const width = tip.offsetWidth,
        height = tip.offsetHeight;
      const left = Math.min(Math.max(margin, box.left + box.width / 2 - width / 2), window.innerWidth - width - margin);
      const below = box.bottom + gap;
      const top = below + height + margin > window.innerHeight ? Math.max(margin, box.top - gap - height) : below;
      tip.style.left = `${Math.round(left)}px`;
      tip.style.top = `${Math.round(top)}px`;
    };
    const show = (element: HTMLElement | SVGElement) => {
      pending = undefined;
      if (!element.isConnected) return;
      anchor = element;
      tip.textContent = element.dataset.tip ?? '';
      // Showing again puts the hint on top of the top layer, above an open modal dialog.
      if (tip.matches(':popover-open')) tip.hidePopover();
      tip.showPopover();
      place(element);
    };
    const hide = () => {
      window.clearTimeout(timer);
      pending = undefined;
      if (anchor) hiddenAt = performance.now();
      anchor = undefined;
      if (tip.matches(':popover-open')) tip.hidePopover();
    };
    const soon = (element: HTMLElement | SVGElement) => {
      if (element === pending) return;
      window.clearTimeout(timer);
      pending = element;
      if (performance.now() - hiddenAt < followMs) show(element);
      else timer = window.setTimeout(() => show(element), restMs);
    };
    const over = (event: PointerEvent) => {
      if (event.pointerType === 'touch') return;
      const element = hinted(event.target);
      if (element === anchor) return;
      if (anchor) hide();
      if (element) soon(element);
      else {
        window.clearTimeout(timer);
        pending = undefined;
      }
    };
    const out = (event: PointerEvent) => {
      const next = event.relatedTarget;
      const element = hinted(event.target);
      if (!element) return;
      if (next instanceof Node && element.contains(next)) return;
      hide();
    };
    const focus = (event: FocusEvent) => {
      const target = event.target;
      if (!(target instanceof Element) || !target.matches(':focus-visible')) return;
      const element = hinted(target);
      if (element) soon(element);
    };
    const key = (event: KeyboardEvent) => {
      if (event.key === 'Escape') hide();
    };
    document.addEventListener('pointerover', over);
    document.addEventListener('pointerout', out);
    document.addEventListener('focusin', focus);
    document.addEventListener('focusout', hide);
    document.addEventListener('pointerdown', hide, true);
    document.addEventListener('keydown', key, true);
    document.addEventListener('scroll', hide, true);
    window.addEventListener('blur', hide);
    return () => {
      hide();
      document.removeEventListener('pointerover', over);
      document.removeEventListener('pointerout', out);
      document.removeEventListener('focusin', focus);
      document.removeEventListener('focusout', hide);
      document.removeEventListener('pointerdown', hide, true);
      document.removeEventListener('keydown', key, true);
      document.removeEventListener('scroll', hide, true);
      window.removeEventListener('blur', hide);
    };
  }, []);
  return <div ref={layer} className="tooltip" popover="manual" role="tooltip" />;
}
