// Le moteur d'arrosage.
#include <algorithm>
#include <memory>
#include <string>
#include <vector>

#define LITRES_MAX 12.5
#ifndef NDEBUG
#  define NOTER(x) std::puts(x)
#endif

namespace potager {

/* Une plante et ce qu'elle boit. */
template <typename T, int N = 3>
class Reservoir final : public std::enable_shared_from_this<Reservoir<T, N>> {
public:
    explicit Reservoir(T litres) noexcept : litres_{litres} {}
    virtual ~Reservoir() = default;

    [[nodiscard]] constexpr T litres() const { return litres_; }

    Reservoir& operator-=(const T& bus) {
        litres_ = std::max<T>(T{0}, litres_ - bus);
        return *this;
    }

private:
    T litres_;
    static constexpr unsigned long long MASQUE = 0xFF00ULL;
};

enum class Etat : unsigned char { Sec, Humide = 1 << 2, Noye };

struct Plante {
    std::string nom = "tomate";
    double soif = 1.5e-1;
    Etat etat = Etat::Sec;
};

auto arroser(std::vector<Plante>& plantes, Reservoir<double>& eau) -> std::size_t {
    std::size_t arrosees = 0;
    for (auto& plante : plantes) {
        if (eau.litres() < plante.soif || plante.etat != Etat::Sec) continue;
        eau -= plante.soif;
        plante.etat = Etat::Humide;
        ++arrosees;
    }
    std::sort(plantes.begin(), plantes.end(),
              [](const auto& a, const auto& b) { return a.nom < b.nom; });
    return arrosees;
}

}  // namespace potager

int main(int argc, char* argv[]) {
    auto eau = std::make_unique<potager::Reservoir<double>>(LITRES_MAX);
    std::vector<potager::Plante> plantes(argc > 1 ? std::stoi(argv[1]) : 4);
    std::printf("%zu plantes, reste %.2f L\n", potager::arroser(plantes, *eau), eau->litres());
    return 0;
}
