//! LED 控制：支持常亮 / 熄灭 / 闪烁 / 心跳四种模式，非阻塞更新。
//!
//! 引脚由配置决定（编译期 `LED_GPIO` / `LED_ACTIVE_LOW`，或运行期 `CFG LED` 命令写入 NVS），
//! 因此使用 `AnyOutputPin::steal(gpio)` 在运行时绑定引脚。

use esp_idf_svc::hal::gpio::{AnyOutputPin, Level, Output, PinDriver};

/// 支持的最大 GPIO 编号（覆盖 ESP32-S3 等大编号芯片；具体芯片有效范围见手册）。
pub const MAX_GPIO: u8 = 48;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LedMode {
    Off,
    On,
    /// 以 `half_ms` 为半周期闪烁（亮 half_ms、灭 half_ms）。
    Blink { half_ms: u32 },
    /// 心跳：每 2 秒一次双闪。
    Heartbeat,
}

impl LedMode {
    pub fn name(&self) -> &'static str {
        match self {
            LedMode::Off => "off",
            LedMode::On => "on",
            LedMode::Blink { .. } => "blink",
            LedMode::Heartbeat => "heartbeat",
        }
    }

    /// 以模式开始时刻为 0 点，判断 `elapsed_ms` 时刻 LED 应亮还是灭。
    pub fn is_on(&self, elapsed_ms: u64) -> bool {
        match self {
            LedMode::Off => false,
            LedMode::On => true,
            LedMode::Blink { half_ms } => {
                let half = (*half_ms).max(1) as u64;
                (elapsed_ms % (half * 2)) < half
            }
            LedMode::Heartbeat => {
                let t = elapsed_ms % 2000;
                t < 80 || (240..320).contains(&t)
            }
        }
    }
}

pub struct Led {
    driver: Option<PinDriver<'static, Output>>,
    gpio: u8,
    active_low: bool,
    mode: LedMode,
    mode_started_ms: u64,
    last_written_on: Option<bool>,
}

fn level_for(on: bool, active_low: bool) -> Level {
    // 高电平点亮：on == true 输出 High；低电平点亮：on == true 输出 Low
    if on != active_low {
        Level::High
    } else {
        Level::Low
    }
}

impl Led {
    /// 绑定 GPIO 并进入默认的心跳模式。
    pub fn new(gpio: u8, active_low: bool, now_ms: u64) -> Result<Self, String> {
        if gpio > MAX_GPIO {
            return Err(format!("GPIO 超出范围 0..={MAX_GPIO}"));
        }
        let mut led = Self {
            driver: None,
            gpio,
            active_low,
            mode: LedMode::Heartbeat,
            mode_started_ms: now_ms,
            last_written_on: None,
        };
        led.attach(gpio, active_low)?;
        led.tick(now_ms);
        Ok(led)
    }

    /// 创建未绑定引脚的实例（引脚初始化失败时固件仍可运行串口等功能）。
    pub fn unbound(gpio: u8, active_low: bool, now_ms: u64) -> Self {
        Self {
            driver: None,
            gpio,
            active_low,
            mode: LedMode::Heartbeat,
            mode_started_ms: now_ms,
            last_written_on: None,
        }
    }

    fn attach(&mut self, gpio: u8, active_low: bool) -> Result<(), String> {
        // SAFETY: 引脚号来自配置，已校验 <= MAX_GPIO；引脚只交给本驱动独占使用。
        let pin = unsafe { AnyOutputPin::steal(gpio) };
        let mut driver = PinDriver::output(pin).map_err(|e| format!("GPIO{gpio}: {e}"))?;
        self.active_low = active_low;
        self.gpio = gpio;
        driver
            .set_level(level_for(false, active_low))
            .map_err(|e| format!("GPIO{gpio}: {e}"))?;
        self.driver = Some(driver);
        self.last_written_on = None;
        Ok(())
    }

    /// 运行期切换引脚 / 极性（旧引脚会先熄灭并被释放）。
    pub fn rebind(&mut self, gpio: u8, active_low: bool, now_ms: u64) -> Result<(), String> {
        if gpio > MAX_GPIO {
            return Err(format!("GPIO 超出范围 0..={MAX_GPIO}"));
        }
        if gpio != self.gpio || self.driver.is_none() {
            // 先在新引脚上建好驱动，成功后再释放旧引脚，避免失败时丢失原状态
            let pin = unsafe { AnyOutputPin::steal(gpio) };
            let new_driver = PinDriver::output(pin).map_err(|e| format!("GPIO{gpio}: {e}"))?;
            if let Some(mut old) = self.driver.take() {
                let _ = old.set_level(level_for(false, self.active_low));
            }
            self.driver = Some(new_driver);
            self.gpio = gpio;
        }
        self.active_low = active_low;
        self.mode_started_ms = now_ms;
        self.last_written_on = None;
        self.tick(now_ms);
        Ok(())
    }

    pub fn set_mode(&mut self, mode: LedMode, now_ms: u64) {
        self.mode = mode;
        self.mode_started_ms = now_ms;
        self.last_written_on = None;
        self.tick(now_ms);
    }

    /// 主循环周期调用；只有输出电平需要变化时才写 GPIO。
    pub fn tick(&mut self, now_ms: u64) {
        let on = self
            .mode
            .is_on(now_ms.saturating_sub(self.mode_started_ms));
        if self.last_written_on == Some(on) {
            return;
        }
        if let Some(driver) = self.driver.as_mut() {
            if let Err(e) = driver.set_level(level_for(on, self.active_low)) {
                log::warn!("设置 LED 电平失败: {e}");
                return;
            }
            self.last_written_on = Some(on);
        }
    }

    pub fn mode(&self) -> LedMode {
        self.mode
    }

    pub fn gpio(&self) -> u8 {
        self.gpio
    }

    pub fn active_low(&self) -> bool {
        self.active_low
    }

    pub fn is_bound(&self) -> bool {
        self.driver.is_some()
    }

    /// 供 STATUS / LED 响应使用的 `k=v` 片段。
    pub fn status_kv(&self) -> String {
        let mut s = format!(
            "mode={} gpio={} active_low={} bound={}",
            self.mode.name(),
            self.gpio,
            self.active_low,
            self.is_bound()
        );
        if let LedMode::Blink { half_ms } = self.mode {
            s.push_str(&format!(" half_ms={half_ms}"));
        }
        s
    }
}
