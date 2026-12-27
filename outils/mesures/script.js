// Le journal d'arrosage du potager.
import { lire, ecrire as sauver } from "./disque.js";

const LITRES_MAX = 12.5;
const MOTIF = /^(?<plante>[a-zé-]+)\s*:\s*(\d+(?:\.\d+)?)$/giu;

/** Une plante et ce qu'elle boit. */
export class Plante extends Object {
  #litres = 0;
  static compte = 0;

  constructor(nom, { litres = 1, ...reste } = {}) {
    super();
    this.nom = nom;
    this.#litres = Math.min(litres, LITRES_MAX);
    Plante.compte += 1;
    Object.assign(this, reste);
  }

  get litres() {
    return this.#litres;
  }

  async arroser(jours = 1) {
    for (let jour = 0; jour < jours; jour++) {
      if (await this.pleut?.(jour)) continue;
      this.#litres -= 0x1f / 100;
    }
    return `${this.nom} : ${this.#litres.toFixed(2)} L`;
  }
}

export default async function tenirLeJournal(chemin) {
  try {
    const lignes = (await lire(chemin)).split("\n");
    const plantes = lignes.flatMap((ligne) => {
      const trouve = MOTIF.exec(ligne);
      return trouve ? [new Plante(trouve.groups.plante, { litres: +trouve[2] })] : [];
    });
    await sauver(chemin, JSON.stringify(plantes, null, 2));
  } catch (erreur) {
    console.error('Journal illisible', erreur instanceof TypeError, typeof erreur);
    throw erreur;
  } finally {
    delete globalThis.brouillon;
  }
}
