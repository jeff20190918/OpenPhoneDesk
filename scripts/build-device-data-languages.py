"""Build the device-data UI and server dictionaries from the translations below."""
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
LANGS = "zh-TW zh-CN ja ko ru es fr de it pt".split()
ROWS = """\
Save|儲存|保存|保存|저장|Сохранить|Guardar|Enregistrer|Speichern|Salva|Salvar
Write contact to iPhone?|要寫入聯絡人至 iPhone 嗎？|要将联系人写入 iPhone 吗？|連絡先を iPhone に書き込みますか？|연락처를 iPhone에 저장할까요?|Записать контакт на iPhone?|¿Guardar contacto en el iPhone?|Écrire le contact sur l’iPhone ?|Kontakt auf das iPhone schreiben?|Scrivere il contatto su iPhone?|Gravar contato no iPhone?
The selected contact will be updated on the iPhone. Changes may also sync to its account.|將更新 iPhone 上的聯絡人，變更也可能同步至其帳號。|将更新 iPhone 上的联系人，变更也可能同步至其账户。|iPhone の連絡先を更新します。アカウントにも同期される場合があります。|iPhone 연락처가 업데이트됩니다. 계정에도 동기화될 수 있습니다.|Контакт на iPhone будет изменён. Изменения могут синхронизироваться с учётной записью.|Se actualizará el contacto del iPhone. Los cambios pueden sincronizarse con su cuenta.|Le contact sur l’iPhone sera modifié. Les changements peuvent aussi être synchronisés avec son compte.|Der Kontakt auf dem iPhone wird aktualisiert. Änderungen können mit dem Konto synchronisiert werden.|Il contatto su iPhone sarà aggiornato. Le modifiche potrebbero sincronizzarsi con l’account.|O contato no iPhone será atualizado. As alterações podem sincronizar com a conta.
Contact updated and verified.|聯絡人已更新並核對。|联系人已更新并核对。|連絡先を更新して確認しました。|연락처를 업데이트하고 확인했습니다.|Контакт обновлён и проверен.|Contacto actualizado y verificado.|Contact mis à jour et vérifié.|Kontakt aktualisiert und geprüft.|Contatto aggiornato e verificato.|Contato atualizado e verificado.
Invalid contact field.|聯絡人欄位無效。|联系人字段无效。|連絡先の項目が無効です。|연락처 필드가 잘못되었습니다.|Недопустимое поле контакта.|Campo de contacto inválido.|Champ de contact invalide.|Ungültiges Kontaktfeld.|Campo del contatto non valido.|Campo de contato inválido.
The contact changed on the iPhone. Refresh before editing.|聯絡人已在 iPhone 上變更，請重新整理後再編輯。|联系人已在 iPhone 上更改，请刷新后再编辑。|iPhone の連絡先が変更されました。更新してから編集してください。|iPhone에서 연락처가 변경되었습니다. 새로 고친 후 편집하세요.|Контакт на iPhone изменился. Обновите данные перед редактированием.|El contacto cambió en el iPhone. Actualice antes de editar.|Le contact a changé sur l’iPhone. Actualisez avant de modifier.|Kontakt auf dem iPhone geändert. Vor dem Bearbeiten aktualisieren.|Il contatto su iPhone è cambiato. Aggiorna prima di modificare.|O contato mudou no iPhone. Atualize antes de editar.
Contact write could not be verified. Refresh and check the iPhone before retrying.|無法確認聯絡人寫入結果。請重新整理並核對 iPhone 後再重試。|无法确认联系人写入结果。请刷新并核对 iPhone 后重试。|書き込み結果を確認できません。iPhone を確認してから再試行してください。|연락처 저장을 확인할 수 없습니다. iPhone을 확인한 후 다시 시도하세요.|Не удалось проверить запись контакта. Проверьте iPhone перед повтором.|No se pudo verificar la escritura. Revise el iPhone antes de reintentar.|Écriture non vérifiée. Vérifiez l’iPhone avant de réessayer.|Schreiben nicht verifiziert. iPhone vor erneutem Versuch prüfen.|Scrittura non verificata. Controlla iPhone prima di riprovare.|Não foi possível verificar a gravação. Confira o iPhone antes de tentar novamente.
The iPhone did not allow this live data read. Check trust and sync settings.|iPhone 未允許即時讀取，請確認信任及同步設定。|iPhone 未允许实时读取，请检查信任和同步设置。|iPhone が読み取りを許可しませんでした。信頼と同期設定を確認してください。|iPhone이 실시간 읽기를 허용하지 않았습니다. 신뢰 및 동기화 설정을 확인하세요.|iPhone не разрешил чтение. Проверьте доверие и синхронизацию.|El iPhone no permitió la lectura. Revise la confianza y sincronización.|L’iPhone a refusé la lecture. Vérifiez la confiance et la synchronisation.|iPhone hat das Lesen verweigert. Vertrauen und Synchronisierung prüfen.|iPhone non ha consentito la lettura. Verifica attendibilità e sincronizzazione.|O iPhone não permitiu a leitura. Verifique confiança e sincronização.
Live data read timed out. Unlock the iPhone and try again.|即時資料讀取逾時，請解鎖 iPhone 後重試。|实时数据读取超时，请解锁 iPhone 后重试。|読み取りがタイムアウトしました。iPhone のロックを解除して再試行してください。|읽기 시간이 초과되었습니다. iPhone 잠금을 해제하고 다시 시도하세요.|Время чтения истекло. Разблокируйте iPhone и повторите.|Se agotó el tiempo. Desbloquee el iPhone y reintente.|Délai de lecture dépassé. Déverrouillez l’iPhone et réessayez.|Zeitüberschreitung. iPhone entsperren und erneut versuchen.|Tempo di lettura scaduto. Sblocca iPhone e riprova.|Tempo de leitura esgotado. Desbloqueie o iPhone e tente novamente.
Invalid contact field.|聯絡人欄位無效。|联系人字段无效。|連絡先の項目が無効です。|연락처 필드가 잘못되었습니다.|Недопустимое поле контакта.|Campo de contacto inválido.|Champ de contact invalide.|Ungültiges Kontaktfeld.|Campo del contatto non valido.|Campo de contato inválido.
Live data|即時資料|实时数据|ライブデータ|실시간 데이터|Данные в реальном времени|Datos en vivo|Données en direct|Live-Daten|Dati in tempo reale|Dados ao vivo
Data viewer|資料檢視器|数据查看器|データビューア|데이터 뷰어|Просмотр данных|Visor de datos|Visionneuse de données|Datenanzeige|Visualizzatore dati|Visualizador de dados
Read backup|讀取備份|读取备份|バックアップを読む|백업 읽기|Прочитать копию|Leer copia|Lire la sauvegarde|Sicherung lesen|Leggi backup|Ler backup
Back up now|立即備份|立即备份|今すぐバックアップ|지금 백업|Создать копию|Crear copia ahora|Sauvegarder maintenant|Jetzt sichern|Esegui backup ora|Fazer backup agora
Save edited copy|儲存修改副本|保存修改副本|編集したコピーを保存|편집한 사본 저장|Сохранить изменённую копию|Guardar copia editada|Enregistrer la copie modifiée|Bearbeitete Kopie speichern|Salva copia modificata|Salvar cópia editada
The original backup will be kept. Restore the new copy separately.|原備份會保留。新副本須另行手動還原。|原备份会保留。新副本需另行手动还原。|元のバックアップは保持されます。新しいコピーは別途復元してください。|원본 백업은 유지됩니다. 새 사본은 별도로 복원하세요.|Исходная копия сохранится. Новую копию восстановите отдельно.|Se conservará la copia original. Restaure la nueva por separado.|La sauvegarde originale sera conservée. Restaurez la nouvelle copie séparément.|Die Original-Sicherung bleibt erhalten. Stellen Sie die neue Kopie separat wieder her.|Il backup originale sarà conservato. Ripristina separatamente la nuova copia.|O backup original será mantido. Restaure a nova cópia separadamente.
Edited copy saved. Restore it from Backups when ready.|修改副本已儲存。準備好後請至備份頁還原。|修改副本已保存。准备好后请到备份页还原。|編集したコピーを保存しました。準備ができたらバックアップ画面から復元してください。|편집한 사본을 저장했습니다. 준비되면 백업 화면에서 복원하세요.|Изменённая копия сохранена. Восстановите её на странице резервных копий.|Copia editada guardada. Restáurela desde Copias de seguridad cuando esté listo.|Copie modifiée enregistrée. Restaurez-la depuis les sauvegardes quand vous le souhaitez.|Bearbeitete Kopie gespeichert. Stellen Sie sie bei Bedarf unter Sicherungen wieder her.|Copia modificata salvata. Ripristinala dalla pagina Backup quando vuoi.|Cópia editada salva. Restaure-a na página de backups quando estiver pronto.
This category has no supported live device interface.|此類別沒有支援的即時裝置介面。|此类别没有支持的实时设备接口。|この種類のライブ接続インターフェイスには対応していません。|이 범주는 실시간 기기 인터페이스를 지원하지 않습니다.|Эта категория не поддерживает прямой интерфейс устройства.|Esta categoría no tiene una interfaz de dispositivo en vivo compatible.|Cette catégorie ne dispose pas d’interface directe prise en charge.|Für diese Kategorie gibt es keine unterstützte Live-Geräteschnittstelle.|Questa categoria non dispone di un’interfaccia diretta supportata.|Esta categoria não tem interface direta compatível.
Reading live iPhone data…|正在讀取 iPhone 即時資料…|正在读取 iPhone 实时数据…|iPhone のライブデータを読み込み中…|iPhone 실시간 데이터 읽는 중…|Чтение данных iPhone…|Leyendo datos en vivo del iPhone…|Lecture des données de l’iPhone…|iPhone-Livedaten werden gelesen…|Lettura dei dati in tempo reale…|Lendo dados ao vivo do iPhone…
{n} records|{n} 筆資料|{n} 条记录|{n} 件|{n}개 항목|Записей: {n}|{n} registros|{n} éléments|{n} Einträge|{n} record|{n} registros
Edit contact|編輯聯絡人|编辑联系人|連絡先を編集|연락처 편집|Изменить контакт|Editar contacto|Modifier le contact|Kontakt bearbeiten|Modifica contatto|Editar contato
First name|名字|名字|名|이름|Имя|Nombre|Prénom|Vorname|Nome|Nome
Middle name|中間名|中间名|ミドルネーム|중간 이름|Второе имя|Segundo nombre|Deuxième prénom|Zweitname|Secondo nome|Nome do meio
Last name|姓氏|姓氏|姓|성|Фамилия|Apellido|Nom de famille|Nachname|Cognome|Sobrenome
Company|公司|公司|会社|회사|Компания|Empresa|Société|Firma|Azienda|Empresa
Phone|電話|电话|電話|전화|Телефон|Teléfono|Téléphone|Telefon|Telefono|Telefone
Email|電子郵件|电子邮件|メール|이메일|Эл. почта|Correo electrónico|E-mail|E-Mail|Email|E-mail
Body|內容|内容|本文|본문|Текст|Contenido|Contenu|Inhalt|Contenuto|Conteúdo
End date|結束日期|结束日期|終了日時|종료 날짜|Дата окончания|Fecha de fin|Date de fin|Enddatum|Data di fine|Data de término
Locked note|已鎖定的備忘錄|已锁定的备忘录|ロックされたメモ|잠긴 메모|Защищённая заметка|Nota bloqueada|Note verrouillée|Gesperrte Notiz|Nota bloccata|Nota bloqueada
Selected backup|所選備份|所选备份|選択したバックアップ|선택한 백업|Выбранная копия|Copia seleccionada|Sauvegarde sélectionnée|Ausgewählte Sicherung|Backup selezionato|Backup selecionado
Edit|編輯|编辑|編集|편집|Изменить|Editar|Modifier|Bearbeiten|Modifica|Editar
Title|標題|标题|タイトル|제목|Заголовок|Título|Titre|Titel|Titolo|Título
Created|建立日期|创建日期|作成日|생성 날짜|Создано|Creado|Création|Erstellt|Creato|Criado
This data is not present in the backup.|備份中沒有此資料。|备份中没有此数据。|バックアップにこのデータはありません。|백업에 이 데이터가 없습니다.|В копии нет этих данных.|Estos datos no están en la copia.|Ces données sont absentes de la sauvegarde.|Diese Daten sind nicht in der Sicherung.|Questi dati non sono nel backup.|Estes dados não estão no backup.
Unable to read this backup database. Check the password and backup integrity.|無法讀取備份資料庫，請檢查密碼及備份完整性。|无法读取备份数据库，请检查密码及备份完整性。|バックアップのデータベースを読めません。パスワードと整合性を確認してください。|백업 데이터베이스를 읽을 수 없습니다. 암호와 무결성을 확인하세요.|Не удалось прочитать базу копии. Проверьте пароль и целостность.|No se pudo leer la base de datos. Compruebe la contraseña y la integridad.|Lecture impossible. Vérifiez le mot de passe et l’intégrité de la sauvegarde.|Datenbank nicht lesbar. Passwort und Integrität prüfen.|Impossibile leggere il database. Verifica password e integrità.|Não foi possível ler o banco. Verifique a senha e a integridade.
Invalid edit fields.|編輯欄位無效。|编辑字段无效。|編集欄が無効です。|편집 필드가 잘못되었습니다.|Недопустимые поля.|Campos de edición inválidos.|Champs de modification invalides.|Ungültige Bearbeitungsfelder.|Campi di modifica non validi.|Campos de edição inválidos.
Record not found.|找不到這筆資料。|找不到此记录。|レコードが見つかりません。|항목을 찾을 수 없습니다.|Запись не найдена.|Registro no encontrado.|Élément introuvable.|Eintrag nicht gefunden.|Record non trovato.|Registro não encontrado.
This backup file metadata is not supported.|不支援此備份檔案的中繼資料格式。|不支持此备份文件的元数据格式。|このメタデータ形式は未対応です。|이 백업 메타데이터 형식은 지원되지 않습니다.|Формат метаданных не поддерживается.|Metadatos de copia no compatibles.|Métadonnées de sauvegarde non prises en charge.|Sicherungsmetadaten werden nicht unterstützt.|Metadati del backup non supportati.|Metadados do backup não compatíveis.
This data category cannot be edited.|此資料類別無法編輯。|此数据类别无法编辑。|この種類のデータは編集できません。|이 데이터 범주는 편집할 수 없습니다.|Эту категорию нельзя изменить.|Esta categoría no se puede editar.|Cette catégorie ne peut pas être modifiée.|Diese Datenkategorie ist nicht bearbeitbar.|Questa categoria non è modificabile.|Esta categoria não pode ser editada.
Editing encrypted backups is not supported.|目前無法編輯加密備份。|目前无法编辑加密备份。|暗号化バックアップの編集には未対応です。|암호화된 백업은 편집할 수 없습니다.|Редактирование зашифрованных копий не поддерживается.|No se pueden editar copias cifradas.|La modification des sauvegardes chiffrées est indisponible.|Verschlüsselte Sicherungen sind nicht bearbeitbar.|I backup cifrati non sono modificabili.|Backups criptografados não podem ser editados.
Unable to validate the edited database.|無法驗證編輯後的資料庫。|无法验证编辑后的数据库。|編集後のデータベースを検証できません。|편집된 데이터베이스를 검증할 수 없습니다.|Не удалось проверить изменённую базу.|No se pudo validar la base editada.|Impossible de valider la base modifiée.|Geänderte Datenbank konnte nicht geprüft werden.|Impossibile verificare il database modificato.|Não foi possível validar o banco editado.
This note cannot be safely edited.|此備忘錄無法安全編輯。|此备忘录无法安全编辑。|このメモは安全に編集できません。|이 메모는 안전하게 편집할 수 없습니다.|Эту заметку нельзя безопасно изменить.|Esta nota no se puede editar de forma segura.|Cette note ne peut pas être modifiée en toute sécurité.|Diese Notiz kann nicht sicher bearbeitet werden.|Questa nota non può essere modificata in sicurezza.|Esta nota não pode ser editada com segurança.
This backup database format is not supported.|不支援此備份資料庫格式。|不支持此备份数据库格式。|このバックアップ形式は未対応です。|이 백업 데이터베이스 형식은 지원되지 않습니다.|Формат базы копии не поддерживается.|Formato de base de copia no compatible.|Format de base de sauvegarde non pris en charge.|Dieses Sicherungsformat wird nicht unterstützt.|Formato del database non supportato.|Formato do banco de backup não compatível.
Invalid backup file identifier.|備份檔案識別碼無效。|备份文件标识符无效。|バックアップのファイル ID が無効です。|백업 파일 식별자가 잘못되었습니다.|Неверный идентификатор файла копии.|Identificador de archivo inválido.|Identifiant de fichier invalide.|Ungültige Sicherungsdatei-ID.|Identificatore del file non valido.|Identificador do arquivo inválido.
"""

translations = {lang: {} for lang in LANGS}
for row in ROWS.splitlines():
    key, *values = row.split("|")
    if len(values) != len(LANGS):
        raise ValueError(key)
    for lang, value in zip(LANGS, values):
        translations[lang][key] = value
data = json.dumps(translations, ensure_ascii=False, indent=2)
(ROOT / "app/locales/device-data.json").write_text(data + "\n", encoding="utf-8")
(ROOT / "app/static/lang/device-data.js").write_text(
    "// Generated by scripts/build-device-data-languages.py\n"
    "for (const [lang, entries] of Object.entries(" + data + ")) Object.assign((I18N[lang] ||= {}), entries);\n",
    encoding="utf-8")
