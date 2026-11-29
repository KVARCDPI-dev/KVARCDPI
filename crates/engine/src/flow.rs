//! Таблица исходящих TCP-потоков: склейка сегментов ClientHello.
//!
//! Хранится в движке, а не в core, потому что вместе с накопленным потоком
//! нужно держать WINDIVERT_ADDRESS — без него не отправить собранные сегменты.

use std::{
    collections::{HashMap, VecDeque},
    time::{Duration, Instant},
};

use kvarcdpi_core::flow::HelloAccum;
use kvarcdpi_core::packet::Parsed;
use windivert_sys::address::WINDIVERT_ADDRESS;

/// Ключ потока: адреса и порты обеих сторон.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Key {
    pub src: u128,
    pub dst: u128,
    pub src_port: u16,
    pub dst_port: u16,
}

pub fn key(pkt: &[u8], p: &Parsed) -> Key {
    let (src, dst) = if p.is_v4 {
        (
            u32::from_be_bytes([pkt[12], pkt[13], pkt[14], pkt[15]]) as u128,
            u32::from_be_bytes([pkt[16], pkt[17], pkt[18], pkt[19]]) as u128,
        )
    } else {
        let mut s = 0u128;
        let mut d = 0u128;
        for i in 0..16 {
            s = (s << 8) | pkt[8 + i] as u128;
            d = (d << 8) | pkt[24 + i] as u128;
        }
        (s, d)
    };
    Key {
        src,
        dst,
        src_port: p.src_port,
        dst_port: p.dst_port,
    }
}

pub struct Entry {
    pub acc: HelloAccum,
    /// Адрес пакета, по которому поток был создан — им же шлём собранные сегменты.
    pub addr: WINDIVERT_ADDRESS,
    pub last_seen: Instant,
    /// ClientHello уже отправлен — дальше пакеты идут как есть.
    pub done: bool,
    /// Seq начала ClientHello — по нему отличаем ретрансмит hello от обычных данных.
    pub hello_seq: u32,
    /// Длина собранного ClientHello в байтах.
    pub hello_len: usize,
    /// Исходные пакеты потока — чтобы вернуть их как есть, если домен не в списке.
    pub raw: Vec<(Vec<u8>, WINDIVERT_ADDRESS)>,
}

pub struct Table {
    map: HashMap<Key, Entry>,
    order: VecDeque<Key>,
    cap: usize,
}

impl Table {
    pub fn new(cap: usize) -> Self {
        Self {
            map: HashMap::new(),
            order: VecDeque::new(),
            cap: cap.max(16),
        }
    }

    pub fn get_mut(&mut self, k: &Key) -> Option<&mut Entry> {
        self.map.get_mut(k)
    }

    pub fn get(&self, k: &Key) -> Option<&Entry> {
        self.map.get(k)
    }

    pub fn insert(&mut self, k: Key, e: Entry) {
        self.map.insert(k, e);
        self.order.push_back(k);
        self.evict();
    }

    /// Убираем старые потоки, чтобы таблица не росла бесконечно.
    fn evict(&mut self) {
        while self.map.len() > self.cap {
            // Сначала выкидываем завершённые потоки — они больше не нужны.
            let mut removed = false;
            for (k, e) in self.map.iter() {
                if e.done {
                    let k = *k;
                    self.map.remove(&k);
                    removed = true;
                    break;
                }
            }
            if !removed {
                let Some(old) = self.order.pop_front() else {
                    break;
                };
                self.map.remove(&old);
            }
        }
        if self.order.len() > self.cap * 2 {
            let mut fresh = VecDeque::with_capacity(self.map.len());
            for k in self.order.iter() {
                if self.map.contains_key(k) {
                    fresh.push_back(*k);
                }
            }
            self.order = fresh;
        }
    }

    /// Новое соединение с тем же портом: старый поток больше не нужен.
    pub fn reset(&mut self, k: &Key) {
        self.map.remove(k);
    }

    /// Потоки, которые давно не получали данных: ClientHello не дописался —
    /// отправляем накопленное как есть, чтобы соединение не висело.
    pub fn drain_stale(&mut self, max_age: Duration) -> Vec<Entry> {
        let now = Instant::now();
        let mut stale = Vec::new();
        let mut dead = Vec::new();
        for (k, e) in self.map.iter() {
            let age = now.duration_since(e.last_seen);
            if e.done {
                if age > max_age * 4 {
                    dead.push(*k);
                }
            } else if age > max_age {
                stale.push(*k);
            }
        }
        let mut out = Vec::with_capacity(stale.len());
        for k in stale {
            if let Some(mut e) = self.map.remove(&k) {
                e.done = true;
                out.push(e);
            }
        }
        for k in dead {
            self.map.remove(&k);
        }
        out
    }

    /// Забрать все потоки — используется при выключении, чтобы оборвать
    /// соединения, которые были установлены через обход DPI.
    pub fn take_all(&mut self) -> Vec<Entry> {
        let keys: Vec<Key> = self.map.keys().copied().collect();
        let mut out = Vec::with_capacity(keys.len());
        for k in keys {
            if let Some(e) = self.map.remove(&k) {
                out.push(e);
            }
        }
        self.order.clear();
        out
    }

    /// Сколько потоков сейчас в таблице (для диагностики).
    #[allow(dead_code)]
    pub fn len(&self) -> usize {
        self.map.len()
    }

    /// Сколько потоков ещё ждут дописывания ClientHello.
    #[allow(dead_code)]
    pub fn active(&self) -> usize {
        self.map.values().filter(|e| !e.done).count()
    }
}
