package com.horitools

import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import org.junit.Rule
import org.junit.Test

class MediaScreenTest {
    @get:Rule val compose = createAndroidComposeRule<MainActivity>()

    @Test fun mediaSettingsRequireExplicitLossyConsent() {
        compose.onNodeWithText("Choose files and convert").performScrollTo().assertIsEnabled()
        compose.onNodeWithText("Operation: Audio").performScrollTo().performClick()
        compose.onNodeWithText("Video", useUnmergedTree = true).performClick()
        compose.onNodeWithText("Choose files and convert").performScrollTo().assertIsNotEnabled()
        compose.onNode(isToggleable()).performScrollTo().performClick()
        compose.onNodeWithText("Choose files and convert").performScrollTo().assertIsEnabled()
        compose.onNodeWithText("Frames per second (1–60)").performScrollTo().performTextReplacement("0")
        compose.onNodeWithText("Choose files and convert").performScrollTo().assertIsNotEnabled()
    }

    @Test fun inspectionAndRemuxAreAccessibleWithoutLossyConsent() {
        compose.onNodeWithText("Inspect files").performScrollTo().assertIsEnabled()
        compose.onNodeWithText("Operation: Audio").performScrollTo().performClick()
        compose.onNodeWithText("Remux", useUnmergedTree = true).performClick()
        compose.onNodeWithText("Container: MKV").assertExists()
        compose.onNodeWithText("Choose files and convert").performScrollTo().assertIsEnabled()
    }
}
