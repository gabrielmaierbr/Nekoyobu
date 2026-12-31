//! Uma imagem completa precisa servir a quem chega depois: leva junto o cabeçalho, que diz como abrir as
//! seguintes. Nem toda placa o repete, e aí só quem estava desde o começo via algo.

use std::ops::Range;

use crate::Codec;

/// O que há no começo de um quadro.
#[derive(Debug, Default, PartialEq, Eq)]
struct Parts {
    /// Onde está o cabeçalho, se veio.
    head: Option<Range<usize>>,
    /// Onde ele deve entrar, se faltar.
    place: usize,
    is_whole: bool,
}

/// O cabeçalho de uma transmissão, para o pôr de volta onde ele falta.
#[derive(Debug, Default)]
pub struct Heads {
    head: Vec<u8>,
}

impl Heads {
    /// O quadro como deve ir, e se é uma imagem completa.
    pub fn complete(&mut self, codec: Codec, mut data: Vec<u8>) -> (Vec<u8>, bool) {
        let parts = match codec {
            Codec::H264 => h264(&data),
            Codec::Av1 => av1(&data),
        };
        match parts.head {
            Some(head) => self.head = data[head].to_vec(),
            None if parts.is_whole => {
                data.splice(parts.place..parts.place, self.head.iter().copied());
            }
            None => {}
        }
        (data, parts.is_whole)
    }

    /// Já se viu um: dá para saber quando um quadro é completo.
    pub const fn is_known(&self) -> bool {
        !self.head.is_empty()
    }
}

/// Onde começa cada pedaço, sem a marca, e onde começa a marca dele.
fn units(data: &[u8]) -> impl Iterator<Item = (usize, usize)> + '_ {
    let mut at = 0;
    std::iter::from_fn(move || {
        let found = data.get(at..)?.windows(3).position(|it| it == [0, 0, 1])? + at;
        at = found + 3;
        // A marca pode ter um zero a mais.
        let begins = if found > 0 && data[found - 1] == 0 { found - 1 } else { found };
        Some((begins, at))
    })
}

fn h264(data: &[u8]) -> Parts {
    const SLICE: u8 = 1;
    const WHOLE: u8 = 5;
    const EXPLAINS: [u8; 2] = [7, 8];
    const BEGINS: u8 = 9;
    let mut parts = Parts::default();
    let mut from = None;
    let mut is_first = true;
    for (begins, at) in units(data) {
        let Some(kind) = data.get(at).map(|it| it & 0x1F) else { break };
        if EXPLAINS.contains(&kind) {
            from.get_or_insert(begins);
            continue;
        }
        if let Some(from) = from.take()
            && parts.head.is_none()
        {
            parts.head = Some(from..begins);
        }
        if kind == BEGINS && is_first {
            is_first = false;
            continue;
        }
        if parts.place == 0 {
            parts.place = begins;
        }
        if kind == SLICE || kind == WHOLE {
            parts.is_whole = kind == WHOLE;
            break;
        }
    }
    parts
}

/// Um número escrito em sete bits por vez, e quantos bytes levou.
fn number(data: &[u8]) -> Option<(usize, usize)> {
    let mut value = 0;
    for (at, byte) in data.iter().take(8).enumerate() {
        value |= usize::from(byte & 0x7F).checked_shl(u32::try_from(at).ok()? * 7)?;
        if byte & 0x80 == 0 {
            return Some((value, at + 1));
        }
    }
    None
}

fn av1(data: &[u8]) -> Parts {
    const HEAD: u8 = 1;
    const BEGINS: u8 = 2;
    const FRAME_HEAD: u8 = 3;
    const FRAME: u8 = 6;
    let mut parts = Parts::default();
    let mut at = 0;
    while let Some(first) = data.get(at) {
        let (kind, has_more, has_size) = ((first >> 3) & 0xF, first & 4 != 0, first & 2 != 0);
        let body = at + 1 + usize::from(has_more);
        let (size, read) = match data.get(body..).filter(|_| has_size).and_then(number) {
            Some(found) => found,
            None if has_size => break,
            None => (data.len().saturating_sub(body), 0),
        };
        let body = body + read;
        let Some(end) = body.checked_add(size).filter(|end| *end <= data.len()) else { break };
        match kind {
            BEGINS if at == 0 => parts.place = end,
            HEAD if parts.head.is_none() && has_size => parts.head = Some(at..end),
            FRAME | FRAME_HEAD => {
                // Um bit diz se só repete uma já mostrada, e os dois seguintes, de que tipo ela é: zero é completa.
                parts.is_whole = data.get(body).is_some_and(|it| it & 0b1110_0000 == 0);
                break;
            }
            _ => {}
        }
        at = end;
    }
    parts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_whole_picture_always_explains_itself_in_h264() {
        let begin = [0, 0, 0, 1, 9, 0x10];
        let head = [0, 0, 0, 1, 0x67, 0x64, 7, 0, 0, 0, 1, 0x68, 0xEE];
        let (whole, next) = ([0, 0, 1, 0x65, 1, 2], [0, 0, 1, 0x41, 3]);
        let first = [&begin[..], &head, &whole].concat();
        let mut heads = Heads::default();
        assert_eq!(heads.complete(Codec::H264, first.clone()), (first.clone(), true));
        assert!(heads.is_known());
        let plain = [&begin[..], &next].concat();
        assert_eq!(heads.complete(Codec::H264, plain.clone()), (plain, false));
        // Uma placa que não o repete: entra logo depois da marca de começo.
        let bare = [&begin[..], &whole].concat();
        assert_eq!(heads.complete(Codec::H264, bare), (first, true));
        let fixed = [&head[..], &whole].concat();
        assert_eq!(heads.complete(Codec::H264, whole.to_vec()), (fixed, true));
    }

    #[test]
    fn a_whole_picture_always_explains_itself_in_av1() {
        let begin = [0x12, 0];
        let head = [0x0A, 3, 1, 2, 3];
        let (whole, next) = ([0x32, 2, 0x10, 9], [0x32, 2, 0x30, 9]);
        let first = [&begin[..], &head, &whole].concat();
        let mut heads = Heads::default();
        assert_eq!(heads.complete(Codec::Av1, first.clone()), (first.clone(), true));
        let plain = [&begin[..], &next].concat();
        assert_eq!(heads.complete(Codec::Av1, plain.clone()), (plain, false));
        let bare = [&begin[..], &whole].concat();
        assert_eq!(heads.complete(Codec::Av1, bare), (first, true));
        // Só repetir uma já mostrada não serve a quem chega.
        let again = [&begin[..], &[0x1A, 1, 0x80]].concat();
        assert!(!heads.complete(Codec::Av1, again).1);
    }

    #[test]
    fn garbage_passes_as_it_came() {
        let mut heads = Heads::default();
        for data in [vec![], vec![0], vec![0xFF; 40], vec![0x32, 0xFF, 0xFF], vec![0, 0, 1]] {
            for codec in [Codec::H264, Codec::Av1] {
                assert_eq!(heads.complete(codec, data.clone()).0, data);
            }
        }
    }
}
