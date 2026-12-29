package io.github.yashwanthkamireddi.skykeep

import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.material3.TextField
import androidx.compose.material3.TextFieldDefaults
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.style.TextAlign
import io.github.yashwanthkamireddi.skykeep.R
import io.github.yashwanthkamireddi.skykeep.ui.theme.GroupShape
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.platform.LocalContext
import androidx.compose.material3.Surface
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.layout.systemBarsPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.Image
import android.net.Uri
import android.content.Intent
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.contentType
import androidx.compose.ui.autofill.ContentType
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import androidx.compose.runtime.LaunchedEffect
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import io.github.yashwanthkamireddi.skykeep.sync.fromEngine
import uniffi.quince_mobile.Account
import uniffi.quince_mobile.EngineException
import uniffi.quince_mobile.SignIn

/**
 * What a sign-in step that failed says under the fields: Apple's (or the engine's) own words
 * when it refused, and `fault` when the engine failed inside itself. UniFFI raises a panic in Rust
 * as an InternalException; only refusals were caught, so one closed Skykeep in the middle of a
 * sign-in. Anything that isn't the engine's is thrown on.
 */
internal fun signInProblem(e: Exception, fault: String): String = when {
  e is EngineException.Failed -> e.reason
  e.fromEngine() -> fault
  else -> throw e
}

private enum class Step { Credentials, Code }

/**
 * Signing in with the Apple Account: the desktop app's own sign-in, in Android's form. Opaque and
 * plain (never over glass), Skykeep's own mark at the top, and exactly what happens to the
 * password said under the fields. Fields carry autofill hints, so a password manager fills
 * them; the code field takes the six digits from the SMS keyboard suggestion. Every call runs
 * off the main thread.
 */
@Composable
fun SignInScreen(account: Account, codeWanted: Boolean = false, onSignedIn: () -> Unit) {
  val context = LocalContext.current
  // Kept through a rotation, and [codeWanted] when Android closed Skykeep while the code was read
  // from a message: Apple still waits for it. The password never is.
  var step by rememberSaveable { mutableStateOf(if (codeWanted) Step.Code else Step.Credentials) }
  var appleId by rememberSaveable { mutableStateOf("") }
  var password by remember { mutableStateOf("") }
  var keepPassword by rememberSaveable { mutableStateOf(true) }
  var known by rememberSaveable { mutableStateOf(false) }
  // Signing in again: the account and the choice made last time are known already.
  LaunchedEffect(Unit) {
    if (known) return@LaunchedEffect
    val (id, keep) = withContext(Dispatchers.IO) { account.appleId() to account.remembersPassword() }
    if (appleId.isEmpty()) appleId = id.orEmpty()
    keepPassword = keep
    known = true
  }
  var code by rememberSaveable { mutableStateOf("") }
  var busy by remember { mutableStateOf(false) }
  var error by remember { mutableStateOf<String?>(null) }
  val scope = rememberCoroutineScope()

  fun run(block: () -> Unit) {
    if (busy) return
    busy = true
    error = null
    scope.launch {
      val fault = context.getString(R.string.signin_engine_fault)
      val failure = withContext(Dispatchers.IO) {
        try { block(); null } catch (e: Exception) { signInProblem(e, fault) }
      }
      busy = false
      error = failure
    }
  }

  // The fields as one inset group, as iOS's sign-in has them: no outlines, a hairline between.
  val fieldColours = TextFieldDefaults.colors(
    focusedContainerColor = Color.Transparent, unfocusedContainerColor = Color.Transparent, disabledContainerColor = Color.Transparent,
    focusedIndicatorColor = Color.Transparent, unfocusedIndicatorColor = Color.Transparent, disabledIndicatorColor = Color.Transparent,
  )
  Column(
    Modifier.fillMaxSize().systemBarsPadding().imePadding().verticalScroll(rememberScrollState())
      .padding(horizontal = 24.dp).padding(top = 40.dp, bottom = 24.dp).widthIn(max = 460.dp),
    verticalArrangement = Arrangement.spacedBy(16.dp),
    horizontalAlignment = Alignment.CenterHorizontally,
  ) {
    Image(painterResource(R.drawable.skykeep_logo), contentDescription = stringResource(R.string.app_name), modifier = Modifier.size(84.dp))
    when (step) {
      Step.Credentials -> {
        Text(stringResource(R.string.signin_title), style = MaterialTheme.typography.headlineMedium, textAlign = TextAlign.Center)
        val submit = {
          run {
            when (account.signIn(appleId.trim(), password, keepPassword)) {
              SignIn.COMPLETE -> scope.launch { onSignedIn() }
              SignIn.NEEDS_CODE -> step = Step.Code
            }
            password = ""
          }
        }
        var shown by remember { mutableStateOf(false) }
        Surface(color = MaterialTheme.colorScheme.surfaceContainer, shape = GroupShape, modifier = Modifier.fillMaxWidth().padding(top = 8.dp)) {
          Column {
            TextField(
              value = appleId, onValueChange = { appleId = it }, label = { Text(stringResource(R.string.signin_apple_id)) },
              singleLine = true, enabled = !busy, colors = fieldColours,
              keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Email, imeAction = ImeAction.Next),
              modifier = Modifier.fillMaxWidth().semantics { contentType = ContentType.Username },
            )
            io.github.yashwanthkamireddi.skykeep.ui.kit.RowDivider()
            TextField(
              value = password, onValueChange = { password = it }, label = { Text(stringResource(R.string.signin_password)) },
              singleLine = true, enabled = !busy, colors = fieldColours,
              visualTransformation = if (shown) VisualTransformation.None else PasswordVisualTransformation(),
              trailingIcon = {
                TextButton(onClick = { shown = !shown }) { Text(stringResource(if (shown) R.string.signin_hide else R.string.signin_show)) }
              },
              keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password, imeAction = ImeAction.Go),
              keyboardActions = KeyboardActions(onGo = { submit() }),
              modifier = Modifier.fillMaxWidth().semantics { contentType = ContentType.Password },
            )
            io.github.yashwanthkamireddi.skykeep.ui.kit.RowDivider()
            io.github.yashwanthkamireddi.skykeep.ui.kit.SwitchRow(stringResource(R.string.signin_remember_password), keepPassword, enabled = !busy) { keepPassword = it }
          }
        }
        error?.let { Text(it, color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodyMedium, modifier = Modifier.fillMaxWidth()) }
        io.github.yashwanthkamireddi.skykeep.ui.kit.PrimaryButton(
          stringResource(R.string.signin_sign_in), { submit() },
          enabled = appleId.isNotBlank() && password.isNotEmpty(), busy = busy,
        )
        TextButton(onClick = {
          runCatching { context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse("https://iforgot.apple.com")).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) }
        }) { Text(stringResource(R.string.signin_forgot), style = MaterialTheme.typography.labelLarge) }
        // What happens to the password, each part literally true of this build: one quiet line,
        // opened on a tap, as Apple's own sign-in links to how it handles data. Shown in full,
        // a paragraph under the form was the most text on the screen.
        var how by remember { mutableStateOf(false) }
        TextButton(onClick = { how = !how }) {
          Text(stringResource(R.string.signin_how_title), style = MaterialTheme.typography.labelLarge)
        }
        if (how) {
          Text(
            stringResource(R.string.signin_how_body),
            style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
            textAlign = TextAlign.Center,
          )
        }
        Text(stringResource(R.string.signin_not_apple), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, textAlign = TextAlign.Center)
      }
      Step.Code -> {
        // Where Apple can send a code: its devices, or a trusted phone number by text. Someone
        // who left the iPhone for Android may have no Apple device at all, and could not sign in
        // with a code that only went to one.
        var options by remember { mutableStateOf<uniffi.quince_mobile.CodeOptions?>(null) }
        var texted by remember { mutableStateOf<uniffi.quince_mobile.TrustedPhone?>(null) }
        LaunchedEffect(Unit) {
          options = withContext(Dispatchers.IO) { runCatching { account.codeOptions() }.getOrNull() }
        }
        val o = options
        val devices = o == null || o.trustedDevices > 0u
        Text(stringResource(R.string.signin_code_title), style = MaterialTheme.typography.headlineMedium, textAlign = TextAlign.Center)
        Text(
          when {
            o?.securityKey == true -> stringResource(R.string.signin_security_key)
            o?.tooManyCodesSent == true -> stringResource(R.string.signin_too_many_codes)
            texted != null -> stringResource(R.string.signin_code_texted, texted!!.maskedNumber)
            devices -> stringResource(R.string.signin_code_devices)
            else -> stringResource(R.string.signin_no_devices)
          },
          style = MaterialTheme.typography.bodyLarge, color = MaterialTheme.colorScheme.onSurfaceVariant, textAlign = TextAlign.Center,
        )
        val submit = {
          run {
            val phone = texted
            if (phone != null) account.submitSmsCode(phone.id, code) else account.submitCode(code)
            scope.launch { onSignedIn() }
          }
        }
        Surface(color = MaterialTheme.colorScheme.surfaceContainer, shape = GroupShape, modifier = Modifier.fillMaxWidth()) {
          TextField(
            value = code, onValueChange = { v -> code = v.filter(Char::isDigit).take(6); if (code.length == 6) submit() },
            label = { Text(stringResource(R.string.signin_code)) }, singleLine = true, enabled = !busy, colors = fieldColours,
            textStyle = MaterialTheme.typography.headlineSmall.copy(letterSpacing = androidx.compose.ui.unit.TextUnit(0.3f, androidx.compose.ui.unit.TextUnitType.Em)),
            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.NumberPassword, imeAction = ImeAction.Done),
            modifier = Modifier.fillMaxWidth().semantics { contentType = ContentType.SmsOtpCode },
          )
        }
        if (busy) CircularProgressIndicator(Modifier.size(24.dp), strokeWidth = 2.5.dp)
        error?.let { Text(it, color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodyMedium, modifier = Modifier.fillMaxWidth()) }
        TextButton(
          onClick = { run { texted?.let { account.sendSms(it.id) } ?: account.resendToDevices() } },
          enabled = !busy && o?.securityKey != true,
        ) { Text(stringResource(R.string.signin_send_new_code), style = MaterialTheme.typography.labelLarge) }
        // Each trusted number Apple will text, the way icloud.com offers them.
        if (o != null && !o.securityKey) for (phone in o.phones) {
          if (texted?.id == phone.id) continue
          TextButton(onClick = { run { account.sendSms(phone.id); texted = phone; code = "" } }, enabled = !busy) {
            Text(stringResource(R.string.signin_text_code_to, phone.maskedNumber), style = MaterialTheme.typography.labelLarge)
          }
        }
        TextButton(onClick = { step = Step.Credentials; code = ""; error = null }, enabled = !busy) { Text(stringResource(R.string.signin_different_account), style = MaterialTheme.typography.labelLarge) }
      }
    }
  }
}
