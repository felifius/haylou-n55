//! Perfis de EQ personalizado guardados no PC (config.txt).
//! O fone guarda só UM EQ personalizado; os perfis ficam aqui e são enviados ao escolher.
use crate::protocol as p;
use crate::sys;

#[derive(Clone, Debug, PartialEq)]
pub struct Profile {
    pub name: String,
    pub gains: [i8; 10],
}

/// Perfis prontos (31 62 125 250 500 1k 2k 4k 8k 16k), criados na primeira vez.
pub const SUGGESTED: [(&str, [i8; 10]); 6] = [
    ("Jogos", [-4, -3, -2, -1, 0, 1, 3, 5, 4, 2]),
    ("Graves+", [7, 6, 5, 3, 1, 0, 0, 0, 0, 0]),
    ("Voz", [-4, -3, -1, 1, 3, 4, 3, 1, 0, -1]),
    ("Filmes", [5, 4, 2, 0, -1, 0, 1, 2, 3, 2]),
    ("Agudos", [0, 0, 0, 0, 0, 1, 2, 4, 5, 5]),
    ("Noite", [-2, -1, 0, 0, 0, 0, -1, -2, -3, -4]),
];

pub fn clean_name(s: &str) -> String {
    let n: String = s.chars().filter(|c| !matches!(c, ':' | ';' | '=' | '\n' | '\r')).collect();
    let n = n.trim().chars().take(20).collect::<String>();
    if n.is_empty() { "Perfil".into() } else { n }
}

pub fn parse(text: &str) -> Vec<Profile> {
    text.split(';')
        .filter_map(|item| {
            let (name, g) = item.split_once(':')?;
            Some(Profile { name: clean_name(name), gains: p::parse_gains(g)? })
        })
        .collect()
}

pub fn serialize(list: &[Profile]) -> String {
    list.iter().map(|x| format!("{}:{}", clean_name(&x.name), p::gains_string(&x.gains))).collect::<Vec<_>>().join(";")
}

pub fn load() -> Vec<Profile> {
    if let Some(v) = sys::config_get("eq_profiles") {
        return parse(&v);
    }
    // primeira vez: perfis prontos + o personalizado da build anterior, se tinha
    let mut list: Vec<Profile> = SUGGESTED.iter().map(|(n, g)| Profile { name: n.to_string(), gains: *g }).collect();
    if let Some(g) = sys::config_get("eq_custom").and_then(|v| p::parse_gains(&v)) {
        if g != [0; 10] {
            list.insert(0, Profile { name: "Meu perfil".into(), gains: g });
        }
    }
    save(&list);
    list
}

pub fn save(list: &[Profile]) {
    sys::config_set("eq_profiles", &serialize(list));
}

pub fn active() -> Option<String> {
    sys::config_get("eq_active").filter(|s| !s.is_empty())
}

pub fn set_active(name: &str) {
    sys::config_set("eq_active", name);
}

/// `name`, ou `name 2`, `name 3`... se outro perfil (fora o `skip`) já usa. Sempre até 20 letras.
pub fn free_name(list: &[Profile], name: &str, skip: Option<usize>) -> String {
    let used = |n: &str| list.iter().enumerate().any(|(j, x)| x.name == n && Some(j) != skip);
    if !used(name) {
        return name.into();
    }
    (2..)
        .map(|i| {
            let end = format!(" {i}");
            name.chars().take(20 - end.len()).collect::<String>().trim_end().to_string() + &end
        })
        .find(|n| !used(n))
        .unwrap()
}

/// Nome livre para um perfil novo: "Perfil 1", "Perfil 2"...
pub fn new_name(list: &[Profile]) -> String {
    (1..).map(|i| format!("Perfil {i}")).find(|n| !list.iter().any(|x| &x.name == n)).unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn roundtrip() {
        let l = vec![
            Profile { name: "Jo:gos".into(), gains: [-4, -3, -2, -1, 0, 1, 3, 5, 4, 2] },
            Profile { name: "B".into(), gains: [0; 10] },
        ];
        let s = serialize(&l);
        let back = parse(&s);
        assert_eq!(back[0].name, "Jogos");
        assert_eq!(back[0].gains, l[0].gains);
        assert_eq!(back.len(), 2);
        assert_eq!(new_name(&back), "Perfil 1");
    }
    #[test]
    fn nome_repetido() {
        let p = |n: &str| Profile { name: n.into(), gains: [0; 10] };
        let l = vec![p("Jogos"), p("Jogos 2"), p("Madrugada sem acorda")];
        assert_eq!(free_name(&l, "Jogos", None), "Jogos 3");
        assert_eq!(free_name(&l, "Jogos", Some(0)), "Jogos");
        assert_eq!(free_name(&l, "Madrugada sem acorda", None), "Madrugada sem acor 2");
    }
}
