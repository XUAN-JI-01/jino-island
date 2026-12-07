//! ActiveSync WBXML subset. Only inline UTF-8 and opaque field data are accepted.
use super::{invalid, Failure};
#[derive(Clone, Default, Debug)]
pub(super) struct Node {
    pub(super) page: u8,
    pub(super) tag: u8,
    pub(super) value: String,
    pub(super) children: Vec<Node>,
}
impl Node {
    pub(super) fn child(&self, page: u8, tag: u8) -> Option<&Node> {
        self.children
            .iter()
            .find(|n| (n.page, n.tag) == (page, tag))
    }
    pub(super) fn text(&self, page: u8, tag: u8) -> &str {
        self.child(page, tag).map_or("", |n| n.value.as_str())
    }
    pub(super) fn required(&self, page: u8, tag: u8) -> Result<&str, Failure> {
        self.child(page, tag)
            .map(|n| n.value.as_str())
            .filter(|s| !s.is_empty())
            .ok_or_else(invalid)
    }
    pub(super) fn take(&mut self, page: u8, tag: u8) -> Option<Self> {
        let i = self
            .children
            .iter()
            .position(|n| (n.page, n.tag) == (page, tag))?;
        Some(self.children.swap_remove(i))
    }
}
pub(super) fn node(page: u8, tag: u8, value: &str, children: Vec<Node>) -> Node {
    Node {
        page,
        tag,
        value: value.into(),
        children,
    }
}
pub(super) fn encode(n: &Node) -> Vec<u8> {
    enum Part<'a> {
        Tag(&'a Node),
        End,
    }
    let mut parts = vec![Part::Tag(n)];
    let mut wire = vec![3, 1, 106, 0];
    let mut page = 0;
    while let Some(part) = parts.pop() {
        match part {
            Part::End => wire.push(1),
            Part::Tag(entry) => {
                if entry.page != page {
                    page = entry.page;
                    wire.extend([0, page]);
                }
                if entry.children.is_empty() && entry.value.is_empty() {
                    wire.push(entry.tag);
                    continue;
                }
                wire.push(entry.tag | 64);
                parts.push(Part::End);
                if !entry.value.is_empty() {
                    wire.push(3);
                    wire.extend_from_slice(entry.value.as_bytes());
                    wire.push(0);
                }
                parts.extend(entry.children.iter().rev().map(Part::Tag));
            }
        }
    }
    wire
}
struct Reader<'a> {
    rest: &'a [u8],
    page: u8,
    budget: usize,
}
impl<'a> Reader<'a> {
    fn byte(&mut self) -> Result<u8, Failure> {
        let (value, tail) = self.rest.split_first().ok_or_else(invalid)?;
        self.rest = tail;
        Ok(*value)
    }
    fn integer(&mut self) -> Result<usize, Failure> {
        let mut result = 0usize;
        for _ in 0..5 {
            let byte = self.byte()?;
            result = result
                .checked_mul(128)
                .and_then(|n| n.checked_add(usize::from(byte & 127)))
                .ok_or_else(invalid)?;
            if byte < 128 {
                return Ok(result);
            }
        }
        Err(invalid())
    }
    fn bytes(&mut self, n: usize) -> Result<&'a [u8], Failure> {
        let (a, b) = self.rest.split_at_checked(n).ok_or_else(invalid)?;
        self.rest = b;
        Ok(a)
    }
    fn token(&mut self) -> Result<u8, Failure> {
        loop {
            let value = self.byte()?;
            if value != 0 {
                return Ok(value);
            }
            self.page = self.byte()?;
        }
    }
    fn element(&mut self, token: u8, depth: u8) -> Result<Node, Failure> {
        if depth >= 64 || token & 128 != 0 || token & 63 < 5 || self.budget == 0 {
            return Err(invalid());
        }
        self.budget -= 1;
        let mut n = Node {
            page: self.page,
            tag: token & 63,
            ..Default::default()
        };
        if token & 64 == 0 {
            return Ok(n);
        }
        loop {
            let action = self.token()?;
            match action {
                1 => return Ok(n),
                3 => {
                    let length = self.rest.iter().position(|c| *c == 0).ok_or_else(invalid)?;
                    let bytes = self.bytes(length)?;
                    self.byte()?;
                    n.value
                        .push_str(std::str::from_utf8(bytes).map_err(|_| invalid())?);
                }
                195 => {
                    let length = self.integer()?;
                    let raw = self.bytes(length)?;
                    n.value.push_str(&String::from_utf8_lossy(raw));
                }
                next => n.children.push(self.element(next, depth + 1)?),
            }
        }
    }
}
pub(super) fn decode(bytes: &[u8]) -> Result<Node, Failure> {
    let mut reader = Reader {
        rest: bytes,
        page: 0,
        budget: 200_000,
    };
    if reader.byte()? != 3 {
        return Err(invalid());
    }
    for expected in [1, 106, 0] {
        if reader.integer()? != expected {
            return Err(invalid());
        }
    }
    let root = reader.token()?;
    let result = reader.element(root, 0)?;
    if reader.rest.is_empty() {
        Ok(result)
    } else {
        Err(invalid())
    }
}
