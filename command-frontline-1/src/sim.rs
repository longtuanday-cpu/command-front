//! Luật chơi thuần Rust, không phụ thuộc Bevy để dễ kiểm thử.

pub const MAP_HALF: f32 = 27.0;
pub const BASE_RADIUS: f32 = 3.6;
pub const BASE_HP: f32 = 1500.0;
pub const UNIT_CAP: usize = 40;
pub const INCOME: u32 = 60;
pub const INCOME_PERIOD: f32 = 3.0;
const BASE_RANGE: f32 = 9.0;
const BASE_DAMAGE: f32 = 18.0;
const BASE_COOLDOWN: f32 = 0.8;
const AGGRO: f32 = 7.0;

pub type Pos = [f32; 2];

pub fn dist(a: Pos, b: Pos) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Team {
    Player,
    Enemy,
}

impl Team {
    pub fn index(self) -> usize {
        match self {
            Team::Player => 0,
            Team::Enemy => 1,
        }
    }
    pub fn other(self) -> Team {
        match self {
            Team::Player => Team::Enemy,
            Team::Enemy => Team::Player,
        }
    }
    pub fn base_pos(self) -> Pos {
        match self {
            Team::Player => [-18.0, -17.0],
            Team::Enemy => [18.0, 17.0],
        }
    }
    fn spawn_pos(self) -> Pos {
        match self {
            Team::Player => [-13.5, -13.0],
            Team::Enemy => [13.5, 13.0],
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Soldier,
    Tank,
}

pub struct Stats {
    pub cost: u32,
    pub hp: f32,
    pub speed: f32,
    pub range: f32,
    pub damage: f32,
    pub cooldown: f32,
}

impl Kind {
    pub fn stats(self) -> Stats {
        match self {
            Kind::Soldier => Stats {
                cost: 100,
                hp: 100.0,
                speed: 3.5,
                range: 4.0,
                damage: 10.0,
                cooldown: 0.7,
            },
            Kind::Tank => Stats {
                cost: 300,
                hp: 360.0,
                speed: 2.2,
                range: 6.0,
                damage: 40.0,
                cooldown: 1.4,
            },
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Difficulty {
    Easy,
    Normal,
    Hard,
}

impl Difficulty {
    fn ai_income(self) -> u32 {
        match self {
            Difficulty::Easy => 40,
            Difficulty::Normal => 60,
            Difficulty::Hard => 85,
        }
    }
    /// AI không chủ động tấn công trước mốc này (giây).
    fn grace(self) -> f32 {
        match self {
            Difficulty::Easy => 60.0,
            Difficulty::Normal => 40.0,
            Difficulty::Hard => 25.0,
        }
    }
    fn wave_size(self) -> usize {
        match self {
            Difficulty::Easy => 4,
            Difficulty::Normal => 6,
            Difficulty::Hard => 8,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum TargetId {
    Unit(u32),
    Base(Team),
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Order {
    /// Đứng gác, tự đuổi địch ở gần.
    Idle,
    /// Đi tới đích, vừa đi vừa bắn, không dừng lại.
    Move(Pos),
    /// Tiến tới đích, dừng lại đánh khi gặp địch.
    AttackMove(Pos),
    Attack(TargetId),
}

#[derive(Clone, Debug)]
pub struct Unit {
    pub id: u32,
    pub team: Team,
    pub kind: Kind,
    pub pos: Pos,
    pub hp: f32,
    pub order: Order,
    cooldown: f32,
}

pub struct Shot {
    pub from: Pos,
    pub to: Pos,
    pub team: Team,
}

pub struct Game {
    pub units: Vec<Unit>,
    pub base_hp: [f32; 2],
    pub credits: [u32; 2],
    pub winner: Option<Team>,
    pub difficulty: Difficulty,
    pub time: f32,
    base_cooldown: [f32; 2],
    income_timer: f32,
    ai_timer: f32,
    next_id: u32,
}

impl Game {
    pub fn new(difficulty: Difficulty) -> Self {
        let mut game = Game {
            units: Vec::new(),
            base_hp: [BASE_HP; 2],
            credits: [500, 300],
            winner: None,
            difficulty,
            time: 0.0,
            base_cooldown: [0.0; 2],
            income_timer: 0.0,
            ai_timer: 0.0,
            next_id: 0,
        };
        for team in [Team::Player, Team::Enemy] {
            for _ in 0..3 {
                game.add_unit(team, Kind::Soldier);
            }
        }
        game
    }

    fn add_unit(&mut self, team: Team, kind: Kind) -> u32 {
        let id = self.next_id;
        self.next_id += 1;
        let slot = self.units.iter().filter(|u| u.team == team).count();
        let base = team.spawn_pos();
        let pos = [
            base[0] + (slot % 4) as f32 * 1.3 - 2.0,
            base[1] + (slot / 4 % 4) as f32 * 1.3 - 2.0,
        ];
        self.units.push(Unit {
            id,
            team,
            kind,
            pos,
            hp: kind.stats().hp,
            order: Order::Idle,
            cooldown: 0.0,
        });
        id
    }

    pub fn count(&self, team: Team) -> usize {
        self.units.iter().filter(|u| u.team == team).count()
    }

    /// Mua quân. Trả về `false` nếu thiếu tiền, đầy quân hoặc ván đã kết thúc.
    pub fn buy(&mut self, team: Team, kind: Kind) -> bool {
        let cost = kind.stats().cost;
        let i = team.index();
        if self.winner.is_some() || self.credits[i] < cost || self.count(team) >= UNIT_CAP {
            return false;
        }
        self.credits[i] -= cost;
        self.add_unit(team, kind);
        true
    }

    /// Lệnh chuột phải của người chơi: bấm vào địch thì tấn công, bấm đất thì di chuyển.
    pub fn command(&mut self, ids: &[u32], point: Pos) {
        let enemy = self
            .units
            .iter()
            .filter(|u| u.team == Team::Enemy && dist(u.pos, point) < 1.0)
            .min_by(|a, b| dist(a.pos, point).total_cmp(&dist(b.pos, point)))
            .map(|u| TargetId::Unit(u.id))
            .or_else(|| {
                (dist(point, Team::Enemy.base_pos()) < BASE_RADIUS)
                    .then_some(TargetId::Base(Team::Enemy))
            });

        let mut slot = 0;
        for unit in self.units.iter_mut() {
            if unit.team != Team::Player || !ids.contains(&unit.id) {
                continue;
            }
            unit.order = match enemy {
                Some(target) => Order::Attack(target),
                None => {
                    // Xếp đội hình 5 cột để quân không chồng lên nhau.
                    let dx = (slot % 5) as f32 * 1.1 - 2.2;
                    let dz = (slot / 5) as f32 * 1.1;
                    Order::Move(clamp_map([point[0] + dx, point[1] + dz]))
                }
            };
            slot += 1;
        }
    }

    fn target_pos(&self, target: TargetId) -> Option<Pos> {
        match target {
            TargetId::Unit(id) => self
                .units
                .iter()
                .find(|u| u.id == id && u.hp > 0.0)
                .map(|u| u.pos),
            TargetId::Base(team) => (self.base_hp[team.index()] > 0.0).then(|| team.base_pos()),
        }
    }

    /// Địch gần nhất trong tầm `radius`, ưu tiên quân trước căn cứ.
    fn nearest_enemy(&self, team: Team, from: Pos, radius: f32) -> Option<TargetId> {
        let unit = self
            .units
            .iter()
            .filter(|u| u.team != team && u.hp > 0.0 && dist(u.pos, from) <= radius)
            .min_by(|a, b| dist(a.pos, from).total_cmp(&dist(b.pos, from)))
            .map(|u| TargetId::Unit(u.id));
        unit.or_else(|| {
            let foe = team.other();
            (self.base_hp[foe.index()] > 0.0 && dist(foe.base_pos(), from) - BASE_RADIUS <= radius)
                .then_some(TargetId::Base(foe))
        })
    }

    fn damage(&mut self, target: TargetId, amount: f32) {
        match target {
            TargetId::Unit(id) => {
                if let Some(u) = self.units.iter_mut().find(|u| u.id == id) {
                    u.hp -= amount;
                }
            }
            TargetId::Base(team) => {
                let hp = &mut self.base_hp[team.index()];
                *hp = (*hp - amount).max(0.0);
            }
        }
    }

    fn economy(&mut self, dt: f32) {
        self.income_timer += dt;
        while self.income_timer >= INCOME_PERIOD {
            self.income_timer -= INCOME_PERIOD;
            self.credits[0] += INCOME;
            self.credits[1] += self.difficulty.ai_income();
        }
    }

    fn ai(&mut self, dt: f32) {
        self.ai_timer += dt;
        if self.ai_timer < 1.0 {
            return;
        }
        self.ai_timer = 0.0;

        // Cứ 4 quân thì mua 1 xe tăng.
        let kind = if self.count(Team::Enemy) % 4 == 3 {
            Kind::Tank
        } else {
            Kind::Soldier
        };
        self.buy(Team::Enemy, kind);

        let home = Team::Enemy.base_pos();
        let threat = self
            .units
            .iter()
            .find(|u| u.team == Team::Player && dist(u.pos, home) < 14.0)
            .map(|u| u.pos);
        let idle = self
            .units
            .iter()
            .filter(|u| u.team == Team::Enemy && u.order == Order::Idle)
            .count();
        let goal = match threat {
            Some(p) => Some(p),
            None if self.time >= self.difficulty.grace() && idle >= self.difficulty.wave_size() => {
                Some(Team::Player.base_pos())
            }
            None => None,
        };
        if let Some(goal) = goal {
            for u in self
                .units
                .iter_mut()
                .filter(|u| u.team == Team::Enemy && u.order == Order::Idle)
            {
                u.order = Order::AttackMove(goal);
            }
        }
    }

    /// Tiến mô phỏng `dt` giây và trả về các phát bắn để vẽ.
    pub fn step(&mut self, dt: f32) -> Vec<Shot> {
        let mut shots = Vec::new();
        if self.winner.is_some() {
            return shots;
        }
        self.time += dt;
        self.economy(dt);
        self.ai(dt);

        for i in 0..self.units.len() {
            if self.units[i].hp <= 0.0 {
                continue;
            }
            let Unit {
                team,
                kind,
                pos,
                order,
                ..
            } = self.units[i];
            let stats = kind.stats();
            self.units[i].cooldown = (self.units[i].cooldown - dt).max(0.0);

            // Mục tiêu bị chỉ định đã chết thì quay về trạng thái chờ.
            let forced = match order {
                Order::Attack(t) if self.target_pos(t).is_some() => Some(t),
                Order::Attack(_) => {
                    self.units[i].order = Order::Idle;
                    None
                }
                _ => None,
            };
            let sight = match order {
                Order::Move(_) => stats.range,
                _ => AGGRO.max(stats.range),
            };
            let target = forced.or_else(|| self.nearest_enemy(team, pos, sight));

            let mut in_range = false;
            if let Some(t) = target {
                if let Some(tp) = self.target_pos(t) {
                    let edge = if matches!(t, TargetId::Base(_)) {
                        BASE_RADIUS
                    } else {
                        0.0
                    };
                    in_range = dist(pos, tp) - edge <= stats.range;
                    if in_range && self.units[i].cooldown <= 0.0 {
                        self.units[i].cooldown = stats.cooldown;
                        self.damage(t, stats.damage);
                        shots.push(Shot {
                            from: pos,
                            to: tp,
                            team,
                        });
                    }
                }
            }

            let chase = target
                .filter(|_| !in_range)
                .and_then(|t| self.target_pos(t));
            let destination = match order {
                Order::Move(p) => Some(p),
                _ if in_range => None,
                Order::AttackMove(p) => Some(chase.unwrap_or(p)),
                Order::Idle | Order::Attack(_) => chase,
            };

            if let Some(goal) = destination {
                let d = dist(pos, goal);
                if d > 0.3 {
                    let step = (stats.speed * dt).min(d);
                    self.units[i].pos = [
                        pos[0] + (goal[0] - pos[0]) / d * step,
                        pos[1] + (goal[1] - pos[1]) / d * step,
                    ];
                } else if matches!(order, Order::Move(_) | Order::AttackMove(_)) {
                    self.units[i].order = Order::Idle;
                }
            }
        }

        self.base_fire(dt, &mut shots);
        self.units.retain(|u| u.hp > 0.0);
        self.separate();

        if self.base_hp[Team::Enemy.index()] <= 0.0 {
            self.winner = Some(Team::Player);
        } else if self.base_hp[Team::Player.index()] <= 0.0 {
            self.winner = Some(Team::Enemy);
        }
        shots
    }

    fn base_fire(&mut self, dt: f32, shots: &mut Vec<Shot>) {
        for team in [Team::Player, Team::Enemy] {
            let i = team.index();
            self.base_cooldown[i] = (self.base_cooldown[i] - dt).max(0.0);
            if self.base_cooldown[i] > 0.0 || self.base_hp[i] <= 0.0 {
                continue;
            }
            let from = team.base_pos();
            let Some(TargetId::Unit(id)) = self.nearest_enemy(team, from, BASE_RANGE) else {
                continue;
            };
            if let Some(to) = self.target_pos(TargetId::Unit(id)) {
                self.base_cooldown[i] = BASE_COOLDOWN;
                self.damage(TargetId::Unit(id), BASE_DAMAGE);
                shots.push(Shot { from, to, team });
            }
        }
    }

    /// Đẩy quân ra khỏi nhau và khỏi căn cứ.
    fn separate(&mut self) {
        const MIN: f32 = 0.9;
        for i in 0..self.units.len() {
            for j in (i + 1)..self.units.len() {
                let (a, b) = (self.units[i].pos, self.units[j].pos);
                let d = dist(a, b);
                if d < MIN {
                    let (nx, nz) = if d > 0.001 {
                        ((b[0] - a[0]) / d, (b[1] - a[1]) / d)
                    } else {
                        (1.0, 0.0)
                    };
                    let push = (MIN - d) * 0.5;
                    self.units[i].pos = [a[0] - nx * push, a[1] - nz * push];
                    self.units[j].pos = [b[0] + nx * push, b[1] + nz * push];
                }
            }
        }
        for u in self.units.iter_mut() {
            for team in [Team::Player, Team::Enemy] {
                let c = team.base_pos();
                let d = dist(u.pos, c);
                if d < BASE_RADIUS && d > 0.001 {
                    u.pos = [
                        c[0] + (u.pos[0] - c[0]) / d * BASE_RADIUS,
                        c[1] + (u.pos[1] - c[1]) / d * BASE_RADIUS,
                    ];
                }
            }
            u.pos = clamp_map(u.pos);
        }
    }
}

fn clamp_map(p: Pos) -> Pos {
    [
        p[0].clamp(-MAP_HALF, MAP_HALF),
        p[1].clamp(-MAP_HALF, MAP_HALF),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 1.0 / 30.0;

    fn run(game: &mut Game, seconds: f32) {
        for _ in 0..(seconds / DT) as usize {
            game.step(DT);
        }
    }

    #[test]
    fn buying_costs_credits() {
        let mut g = Game::new(Difficulty::Normal);
        assert!(g.buy(Team::Player, Kind::Tank));
        assert_eq!(g.credits[0], 200);
        assert!(!g.buy(Team::Player, Kind::Tank));
        assert_eq!(g.count(Team::Player), 4);
    }

    #[test]
    fn move_order_reaches_destination() {
        let mut g = Game::new(Difficulty::Normal);
        let id = g.units[0].id;
        g.command(&[id], [-8.0, -12.0]);
        run(&mut g, 5.0);
        let u = g.units.iter().find(|u| u.id == id).unwrap();
        assert!(dist(u.pos, [-10.2, -12.0]) < 1.0, "{:?}", u.pos);
        assert_eq!(u.order, Order::Idle);
    }

    #[test]
    fn clicking_enemy_base_orders_attack() {
        let mut g = Game::new(Difficulty::Normal);
        let id = g.units[0].id;
        g.command(&[id], Team::Enemy.base_pos());
        assert_eq!(g.units[0].order, Order::Attack(TargetId::Base(Team::Enemy)));
    }

    #[test]
    fn idle_player_loses_on_every_difficulty() {
        for d in [Difficulty::Easy, Difficulty::Normal, Difficulty::Hard] {
            let mut g = Game::new(d);
            run(&mut g, 900.0);
            assert_eq!(g.winner, Some(Team::Enemy), "{d:?}");
            println!("{d:?}: thua sau {:.0}s", g.time);
        }
    }

    /// Người chơi máy: mua liên tục, đủ `wave` quân thì tổng tấn công.
    fn bot(d: Difficulty, wave: usize) -> (Option<Team>, f32) {
        let mut g = Game::new(d);
        let mut attacking = false;
        for frame in 0..(900.0 / DT) as usize {
            if frame % 30 == 0 {
                let kind = if g.count(Team::Player) % 4 == 3 {
                    Kind::Tank
                } else {
                    Kind::Soldier
                };
                g.buy(Team::Player, kind);
                attacking = g.count(Team::Player) >= if attacking { 4 } else { wave };
                if attacking {
                    let ids: Vec<u32> = g
                        .units
                        .iter()
                        .filter(|u| u.team == Team::Player)
                        .map(|u| u.id)
                        .collect();
                    g.command(&ids, Team::Enemy.base_pos());
                }
            }
            g.step(DT);
        }
        (g.winner, g.time)
    }

    #[test]
    fn active_player_can_win() {
        for d in [Difficulty::Easy, Difficulty::Normal] {
            let results: Vec<_> = [8, 12, 16, 20].iter().map(|&w| bot(d, w)).collect();
            println!("{d:?}: {results:?}");
            assert!(
                results.iter().any(|r| r.0 == Some(Team::Player)),
                "{d:?} {results:?}"
            );
        }
        println!(
            "Hard: {:?}",
            [8, 12, 16, 20].map(|w| bot(Difficulty::Hard, w))
        );
    }
}
