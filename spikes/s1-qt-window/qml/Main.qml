import QtQuick
import QtQuick.Controls.Basic
import s1.proof

ApplicationWindow {
    visible: true
    width: 420
    height: 220
    title: "Steward S1 proof"

    Counter {
        id: counter
    }

    Column {
        anchors.centerIn: parent
        spacing: 16

        Label {
            text: counter.message
            anchors.horizontalCenter: parent.horizontalCenter
            Accessible.name: text
        }

        Button {
            text: "Press"
            anchors.horizontalCenter: parent.horizontalCenter
            onClicked: counter.press()
        }
    }
}
