# Le guide du jardin

Un carnet pour **retrouver** *vite* ce qui a été planté, écrit par `outils/carnet.py`. Un
paragraphe assez long se replie au mot, et garde ses ~~erreurs~~ corrections.

## Au printemps

- Semer les tomates à l'abri.
  - Les repiquer en mai.
  - Une tous les soixante centimètres.
- Tailler les rosiers.

1. Bêcher.
2. Pailler.
3. Arroser.

- [x] Commander les graines
- [ ] Réparer la serre

### Combien d'eau

| Plante | Litres | Quand |
|:-------|-------:|:-----:|
| Tomate |      2 | matin |
| Rosier |     10 | soir  |

> Mieux vaut arroser **peu et souvent**.
>
> La terre reste fraîche.

```python
def arroser(plantes, litres=2):
    # Une fois par jour.
    for plante in plantes:
        print(f"{plante} : {litres} litres")
```

---

La suite est dans [les fiches](docs/fiches.md) et sur [un site](https://exemple.fr).
L'arrosage se lance avec [cet outil](outils/arroser.exe).
