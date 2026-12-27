import React, { useEffect, useState, type ReactNode } from "react";

/** Ce que montre une plante du potager. */
interface Proprietes<T extends string = "tomate" | "basilic"> {
  readonly nom: T;
  litres?: number;
  enfants?: ReactNode;
  surArrosage(litres: number): Promise<void> | void;
}

type Etat = { arrosee: boolean; quand: Date | null };

enum Soif {
  Aucune = 0,
  Forte = 1 << 1,
}

const formater = <N extends number>(litres: N): string => `${litres.toFixed(1)} L`;

export function Bouton({ nom, litres = 1.5, enfants, surArrosage }: Proprietes) {
  const [etat, poser] = useState<Etat>({ arrosee: false, quand: null });

  useEffect(() => {
    if (!etat.arrosee) return;
    const minuteur = setTimeout(() => poser((avant) => ({ ...avant, arrosee: false })), 2_000);
    return () => clearTimeout(minuteur);
  }, [etat.arrosee]);

  const soif = litres > 1 ? Soif.Forte : Soif.Aucune;
  return (
    <section className="plante" data-soif={soif} style={{ opacity: etat.arrosee ? 1 : 0.6 }}>
      {/* Le nom, puis ce qu'elle boit. */}
      <h2>{nom as string}</h2>
      <button
        type="button"
        disabled={etat.arrosee}
        onClick={async () => {
          await surArrosage(litres);
          poser({ arrosee: true, quand: new Date() });
        }}
      >
        Arroser de {formater(litres)} &amp; attendre
      </button>
      {enfants ?? <span>Rien d'autre à dire.</span>}
    </section>
  );
}

export default React.memo(Bouton) satisfies React.ComponentType<Proprietes>;
