package com.horitools

import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import org.junit.Rule
import org.junit.Test

class MediaScreenTest {
    @get:Rule val compose = createAndroidComposeRule<MainActivity>()

    private fun reveal(text: String): SemanticsNodeInteraction {
        compose.onNodeWithTag("media-list").performScrollToNode(hasText(text))
        return compose.onNodeWithText(text)
    }

    @Test fun mediaSettingsRequireExplicitLossyConsent() {
        reveal("Choose files and convert").assertIsEnabled()
        reveal("Operation: Audio").performClick()
        compose.onNodeWithText("Video", useUnmergedTree = true).performClick()
        reveal("Choose files and convert").assertIsNotEnabled()
        compose.onNodeWithTag("media-list").performScrollToNode(isToggleable())
        compose.onNode(isToggleable()).performClick()
        reveal("Choose files and convert").assertIsEnabled()
        reveal("Frames per second (1–60)").performTextReplacement("0")
        reveal("Choose files and convert").assertIsNotEnabled()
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
        reveal("Operation: Video").assertExists()
    }

    @Test fun inspectionAndRemuxAreAccessibleWithoutLossyConsent() {
        compose.onNodeWithText("Inspect files").performScrollTo().assertIsEnabled()
        reveal("Operation: Audio").performClick()
        compose.onNodeWithText("Remux", useUnmergedTree = true).performClick()
        compose.onNodeWithText("Container: MKV").assertExists()
        reveal("Choose files and convert").assertIsEnabled()
    }
}
