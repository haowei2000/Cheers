package com.cheers.android.ui

import android.net.Uri
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.foundation.layout.Column
import androidx.navigation.compose.currentBackStackEntryAsState
import androidx.lifecycle.viewmodel.compose.viewModel
import androidx.lifecycle.compose.LifecycleResumeEffect
import androidx.compose.ui.Modifier
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.navigation.NavType
import androidx.navigation.compose.NavHost
import androidx.navigation.compose.composable
import androidx.navigation.compose.rememberNavController
import androidx.navigation.navArgument
import com.cheers.android.di.AppContainer
import com.cheers.android.di.SessionState
import com.cheers.android.ui.chat.ChatScreen
import com.cheers.android.ui.components.ProvideResponsivePresentationLevel
import com.cheers.android.ui.conversations.ConversationsScreen
import com.cheers.android.ui.login.LoginScreen
import com.cheers.android.ui.settings.SettingsScreen

/**
 * Root gate: DataStore session decides between the login screen and the main
 * nav graph, so signing in/out anywhere flips the whole tree reactively.
 */
@Composable
fun CheersApp(container: AppContainer) {
    val sessionState by container.sessionState.collectAsStateWithLifecycle()
    ProvideResponsivePresentationLevel {
        when (val state = sessionState) {
            SessionState.Loading -> {
                Box(
                    modifier = Modifier
                        .fillMaxSize()
                        .background(MaterialTheme.colorScheme.background),
                )
            }
            SessionState.LoggedOut -> LoginScreen(container)
            is SessionState.LoggedIn -> key(state.session.identity) {
                MainNavHost(container, state.session.loginEpoch)
            }
        }
    }
}

@Composable
private fun MainNavHost(container: AppContainer, epoch: String) {
    val nav = rememberNavController()
    val entry by nav.currentBackStackEntryAsState()
    val page = Destination.entries.find { it.name == entry?.destination?.route }
    val mobile: MobileViewModel = viewModel(key = epoch, factory = MobileViewModel.factory(container))
    val state by mobile.state.collectAsStateWithLifecycle()
    fun select(destination: Destination) {
        if (page == destination) return
        nav.navigate(destination.name) {
            popUpTo(Destination.Chats.name) { saveState = true }
            launchSingleTop = true
            restoreState = true
        }
    }
    fun open(id: String, title: String, dm: Boolean) {
        select(Destination.Chats)
        nav.navigate("chat/${Uri.encode(id)}?title=${Uri.encode(title)}&dm=$dm") { launchSingleTop = true }
    }
    LaunchedEffect(state.open) {
        state.open?.let {
            mobile.opened()
            open(it.channelId, it.peerName ?: it.name, true)
        }
    }
    if (page != null) LifecycleResumeEffect(page) {
        mobile.refresh(page)
        onPauseOrDispose { }
    }
    Column(Modifier.fillMaxSize().background(MaterialTheme.colorScheme.background)) {
        NavHost(navController = nav, startDestination = Destination.Chats.name, modifier = Modifier.weight(1f)) {
            composable(Destination.Chats.name) {
                ConversationsScreen(container, ::open)
            }
            composable("chat/{channelId}?title={title}&dm={dm}", arguments = listOf(
                navArgument("channelId") { type = NavType.StringType },
                navArgument("title") { type = NavType.StringType; defaultValue = "" },
                navArgument("dm") { type = NavType.BoolType; defaultValue = false },
            )) { detail ->
                val args = detail.arguments
                ChatScreen(container, args?.getString("channelId").orEmpty(), args?.getString("title").orEmpty(),
                    args?.getBoolean("dm") ?: false, { nav.popBackStack() }, mobile)
            }
            for (destination in listOf(Destination.Activity, Destination.Fleet, Destination.Friends)) {
                composable(destination.name) { DirectoryPage(destination, mobile, state) }
            }
            composable(Destination.Settings.name) {
                SettingsScreen(container) { Devices(mobile, state) }
            }
        }
        if (page != null) {
            val pending = state.invites.size + state.approvals.count { it.msgId !in state.decisions }
            MainTabs(page, pending, ::select)
        }
    }
}
