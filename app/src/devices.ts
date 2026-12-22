// Aperçu par appareil : le chapitre découpé en écrans, aux proportions d'une
// liseuse, d'un téléphone ou d'une tablette.
//
// Les écrans sont à la même échelle les uns par rapport aux autres (environ
// 6 pixels par millimètre, comme un téléphone) : le texte y a donc sa taille
// relative réelle. La police reste une approximation, car celles des liseuses
// (Bookerly chez Amazon) ne peuvent pas être fournies avec Manuce.
//
// Le découpage est fait par le navigateur, avec des colonnes de la largeur de
// l'écran : tourner la page revient à décaler le texte d'une colonne.

import { tn } from "./i18n";

export type DeviceId = "kindle" | "kobo" | "phone" | "tablet";

export interface Device {
  id: DeviceId;
  label: string;
  width: number;
  height: number;
  /** Marges de l'écran : côtés, puis haut et bas. */
  margin: [number, number];
  /** Taille de texte habituelle de l'appareil. */
  text: number;
  fonts: string;
  paper: string;
  /** Encre électronique : tout est en niveaux de gris, images comprises. */
  gray: boolean;
}

export const DEVICES: Device[] = [
  {
    id: "kindle",
    label: tn("Kindle (7 pouces)"),
    width: 642,
    height: 853,
    margin: [48, 58],
    text: 24,
    fonts: "Bookerly, Literata, Georgia, 'Libertinus Serif', serif",
    paper: "#f1f0ea",
    gray: true,
  },
  {
    id: "kobo",
    label: tn("Kobo (6 pouces)"),
    width: 546,
    height: 736,
    margin: [38, 52],
    text: 22,
    fonts: "Georgia, 'Libertinus Serif', serif",
    paper: "#efeee8",
    gray: true,
  },
  {
    id: "phone",
    label: tn("Téléphone"),
    width: 390,
    height: 780,
    margin: [24, 54],
    text: 18,
    fonts: "'Iowan Old Style', Palatino, Georgia, 'Libertinus Serif', serif",
    paper: "#ffffff",
    gray: false,
  },
  {
    id: "tablet",
    label: tn("Tablette (11 pouces)"),
    width: 947,
    height: 1262,
    margin: [110, 90],
    text: 24,
    fonts: "'Iowan Old Style', Palatino, Georgia, 'Libertinus Serif', serif",
    paper: "#ffffff",
    gray: false,
  },
];

/** Tailles de texte proposées par « A− » et « A+ », par rapport à l'habituelle. */
export const TEXT_SCALES = [0.7, 0.8, 0.9, 1, 1.15, 1.3, 1.5, 1.75, 2];

export class DevicePreview {
  private device = DEVICES[0];
  private scale = TEXT_SCALES.indexOf(1);
  private html = "";
  private page = 0;
  private pages = 1;

  /**
   * `screen` contient `frame` ; `onPage` reçoit la page affichée (à partir
   * de 1) et leur nombre.
   */
  constructor(
    private screen: HTMLElement,
    private frame: HTMLIFrameElement,
    private onPage: (page: number, pages: number) => void,
  ) {
    frame.addEventListener("load", () => this.paginate());
    // À l'image suivante : ajuster tout de suite relancerait l'observation en boucle.
    new ResizeObserver(() => requestAnimationFrame(() => this.fit())).observe(screen.parentElement!);
    window.addEventListener("resize", () => this.fit());
  }

  /** Montre un chapitre, depuis sa première ou sa dernière page, ou sans tourner la page. */
  show(html: string, at: "start" | "end" | "stay") {
    this.html = html;
    if (at !== "stay") this.page = this.place = at === "end" ? Number.MAX_SAFE_INTEGER : 0;
    this.render();
  }

  setDevice(id: string) {
    this.device = DEVICES.find((d) => d.id === id) ?? DEVICES[0];
    this.page = this.place = 0;
    this.render();
  }

  /** Texte plus grand ou plus petit : on reste au même endroit du chapitre. */
  resizeText(step: number) {
    const next = Math.min(TEXT_SCALES.length - 1, Math.max(0, this.scale + step));
    if (next === this.scale) return;
    this.scale = next;
    this.render(true);
  }

  get canShrink() {
    return this.scale > 0;
  }

  get canGrow() {
    return this.scale < TEXT_SCALES.length - 1;
  }

  /** Tourne la page ; faux au bout du chapitre. */
  turn(step: number): boolean {
    const next = this.page + step;
    if (next < 0 || next >= this.pages) return false;
    this.goTo(next);
    this.place = this.page / this.pages;
    return true;
  }

  /**
   * Endroit du chapitre où le lecteur s'est arrêté (de 0 à 1). Il ne bouge que
   * s'il tourne la page : changer plusieurs fois la taille ne le fait pas dériver.
   */
  private place = 0;
  private resized = false;

  private render(resized = false) {
    this.fit();
    if (!this.html) return;
    // Deux changements rapprochés : le premier n'a pas encore été paginé.
    this.resized ||= resized;
    const d = this.device;
    const [mx, my] = d.margin;
    const style = `
      html { overflow: hidden; background: ${d.paper}; }
      body {
        box-sizing: border-box; width: ${d.width}px; height: ${d.height}px; max-width: none;
        margin: 0; padding: ${my}px ${mx}px;
        columns: auto ${d.width - 2 * mx}px; column-gap: ${2 * mx}px; column-fill: auto;
        font: ${d.text * TEXT_SCALES[this.scale]}px/normal ${d.fonts}; color: #161616;
        overflow-wrap: break-word;
      }
      figure.full-page { break-before: column; break-after: column; }
      img { max-height: ${d.height - 2 * my - 40}px; object-fit: contain; }`;
    // Un clic sur un lien de l'aperçu ne doit rien ouvrir (fenêtre bloquée par le bac à sable).
    this.frame.srcdoc = this.html
      .replace(/<head>/i, '<head><base target="_blank"/>')
      .replace(/<\/head>/i, `<style>${style}</style></head>`);
  }

  private paginate() {
    const body = this.frame.contentDocument?.body;
    if (!body) return;
    // La dernière colonne n'a pas de marge à sa droite : on arrondit vers le haut.
    this.pages = Math.max(1, Math.ceil((body.scrollWidth - this.device.margin[0]) / this.device.width));
    this.goTo(this.resized ? Math.floor(this.place * this.pages + 0.001) : this.page);
    if (!this.resized) this.place = this.page / this.pages;
    this.resized = false;
  }

  private goTo(page: number) {
    this.page = Math.min(this.pages - 1, Math.max(0, page));
    const body = this.frame.contentDocument?.body;
    if (body) body.style.transform = `translateX(${-this.page * this.device.width}px)`;
    this.onPage(this.page + 1, this.pages);
  }

  /** Réduit l'écran pour qu'il tienne dans le panneau, sans jamais l'agrandir. */
  private fit() {
    const d = this.device;
    const room = this.screen.parentElement!;
    // 18 px : le cadre de l'appareil.
    const k = Math.min(1, (room.clientWidth - 18) / d.width, (room.clientHeight - 18) / d.height);
    if (k <= 0) return;
    this.frame.style.width = `${d.width}px`;
    this.frame.style.height = `${d.height}px`;
    this.frame.style.transform = `scale(${k})`;
    this.frame.style.filter = d.gray ? "grayscale(1)" : "";
    this.screen.style.width = `${d.width * k}px`;
    this.screen.style.height = `${d.height * k}px`;
    this.screen.dataset.device = d.id;
  }
}
