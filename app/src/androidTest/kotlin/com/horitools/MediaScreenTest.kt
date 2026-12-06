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

    @Test fun settingsAndPendingPickerSurviveRotation() {
        compose.activityRule.scenario.onActivity { activity ->
            val model = androidx.lifecycle.ViewModelProvider(activity)[MediaViewModel::class.java]
            model.options = MediaOptions(mode = "Video", width = "640", height = "480", consent = true)
            model.selectedOptions = model.options
            model.inspecting = true
            model.pickerPending = true
        }
        compose.activityRule.scenario.recreate()
        compose.activityRule.scenario.onActivity { activity ->
            val model = androidx.lifecycle.ViewModelProvider(activity)[MediaViewModel::class.java]
            org.junit.Assert.assertEquals("640", model.selectedOptions.width)
            org.junit.Assert.assertTrue(model.inspecting)
            org.junit.Assert.assertTrue(model.pickerPending)
        }
        compose.onNodeWithText("Operation: Video").performScrollTo().assertExists()
    }

    @Test fun inspectionAndRemuxAreAccessibleWithoutLossyConsent() {
        compose.onNodeWithText("Inspect files").performScrollTo().assertIsEnabled()
        compose.onNodeWithText("Operation: Audio").performScrollTo().performClick()
        compose.onNodeWithText("Remux", useUnmergedTree = true).performClick()
        compose.onNodeWithText("Container: MKV").assertExists()
        compose.onNodeWithText("Choose files and convert").performScrollTo().assertIsEnabled()
    }
}
