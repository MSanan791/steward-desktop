//! A QObject whose state and logic live in Rust. QML only renders `message`
//! and calls `press`.

use std::pin::Pin;

use cxx_qt::CxxQtType;
use cxx_qt_lib::QString;

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qproperty(QString, message)]
        type Counter = super::CounterRust;

        #[qinvokable]
        fn press(self: Pin<&mut Counter>);
    }
}

pub struct CounterRust {
    message: QString,
    presses: u32,
}

impl Default for CounterRust {
    fn default() -> Self {
        Self {
            message: QString::from("Rust has received 0 presses"),
            presses: 0,
        }
    }
}

impl qobject::Counter {
    pub fn press(mut self: Pin<&mut Self>) {
        self.as_mut().rust_mut().presses += 1;
        let message = format!("Rust has received {} presses", self.presses);
        self.set_message(QString::from(message.as_str()));
    }
}
